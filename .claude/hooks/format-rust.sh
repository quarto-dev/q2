#!/bin/bash

# PostToolUse hook: rustfmt the Rust files an agent changed.
#
# - Edit/Write: format the file named by tool_input.file_path, in whichever
#   checkout (main or a .worktrees/* worktree) holds it.
# - Bash (and anything else): format the .rs files that are modified or
#   untracked and changed since this hook last ran in that checkout. This
#   catches bulk edits made with sed, perl, scripts or `git apply`, which
#   never pass through Edit/Write (GH #1618). It looks at the project's
#   checkout, the checkout holding the tool call's cwd, and every worktree
#   whose path the command names (`cd <worktree> && ...`, `git -C
#   <worktree>`). The nightly sweep's agents work that way in
#   .worktrees/autofix, so a hook that looked only at $CLAUDE_PROJECT_DIR
#   let unformatted code reach CI (PR #1617, bd-clpqi9y3). Worktrees the
#   command doesn't name are left alone: another session may be editing
#   them.
#
# Each file is formatted with the edition of the crate that owns it (the
# nearest Cargo.toml; `edition.workspace = true` means the workspace's),
# matching what `cargo fmt --all` does in CI. The workspace mixes 2018,
# 2021 and 2024 crates, and the edition changes both parsing (let chains)
# and style. rustfmt leaves already-formatted files untouched, so their
# mtimes don't change and nothing rebuilds.
#
# The hook never fails the tool call: a file that doesn't parse yet
# (mid-edit, conflict markers) is left alone. If rustfmt itself can't run
# (not on PATH, component missing), it tells the agent so instead of
# skipping silently, since then nothing gets formatted at all.
#
# Without jq the hook can't read which file or worktree the tool call
# touched, so it only formats the project's own checkout. It says so when
# the input mentions a .rs file (not on every `ls`).

input=$(cat)
tool_name=$(jq -r '.tool_name // empty' <<<"$input" 2>/dev/null)

cd "$CLAUDE_PROJECT_DIR" 2>/dev/null || exit 0
project_root=$(git rev-parse --show-toplevel 2>/dev/null) || exit 0

# Print the edition for the crate that owns $1 (a path relative to the
# current directory, which is the checkout's root).
edition_for() {
    local dir manifest line
    dir=$(dirname "$1")
    while :; do
        manifest="$dir/Cargo.toml"
        if [[ -f "$manifest" ]]; then
            line=$(grep -E '^[[:space:]]*edition([[:space:]]*=|\.workspace)' "$manifest" | head -n1)
            if [[ "$line" =~ \"(20[0-9]{2})\" ]]; then
                echo "${BASH_REMATCH[1]}"
                return
            elif [[ -n "$line" ]]; then
                # edition.workspace = true / edition = { workspace = true }
                line=$(grep -E '^[[:space:]]*edition[[:space:]]*=' Cargo.toml | head -n1)
                [[ "$line" =~ \"(20[0-9]{2})\" ]] && echo "${BASH_REMATCH[1]}" && return
            fi
            # A [workspace]-only manifest has no edition; keep walking up.
            if grep -qE '^\[package\]' "$manifest"; then
                echo 2015 # Cargo's default when a package omits it
                return
            fi
        fi
        [[ "$dir" == "." || "$dir" == "/" ]] && break
        dir=$(dirname "$dir")
    done
    echo 2015
}

rustfmt_broken=""

# Format files (paths relative to checkout root $1) in that checkout.
format_in() {
    local root=$1 ed i f
    shift
    (($#)) || return 0
    cd "$root" || return 0
    if ! rustfmt --version >/dev/null 2>&1; then
        rustfmt_broken=1
        return 0
    fi
    # Run rustfmt once per edition. (No associative arrays: macOS
    # /bin/bash is 3.2.)
    local files=("$@") editions=() batch
    for f in "${files[@]}"; do
        editions+=("$(edition_for "$f")")
    done
    for ed in $(printf '%s\n' "${editions[@]}" | sort -u); do
        batch=()
        for i in "${!files[@]}"; do
            [[ "${editions[$i]}" == "$ed" ]] && batch+=("${files[$i]}")
        done
        rustfmt --edition "$ed" -- "${batch[@]}" >/dev/null 2>&1
    done
}

# Format the .rs files changed in checkout $1 since the hook last ran there.
format_changed_in() {
    local root=$1 stamp next f files=()
    cd "$root" || return 0
    # --git-path is per worktree, so each checkout keeps its own stamp.
    stamp="$(git rev-parse --git-path claude-format-rust.stamp)"
    # Write the new stamp *before* listing, so an edit that lands while
    # we run is picked up next time instead of being lost.
    next="$stamp.next"
    touch "$next"
    while IFS= read -r f; do
        [[ -f "$f" ]] || continue
        # Skip only files strictly older than the last run: mtimes may
        # have one-second resolution, and an edit in the same second as
        # the last run must not be missed.
        [[ -f "$stamp" && "$f" -ot "$stamp" ]] && continue
        files+=("$f")
    done < <(
        {
            git diff --name-only --diff-filter=d HEAD -- '*.rs' 2>/dev/null
            git ls-files --others --exclude-standard -- '*.rs' 2>/dev/null
        } | sort -u
    )
    mv -f "$next" "$stamp"
    format_in "$root" ${files[@]+"${files[@]}"}
}

# Succeed when $1 contains path $2 as a whole path: followed by the end of
# the string or a character that can't continue a path component, so
# .worktrees/foo doesn't match inside .worktrees/foo-bar.
mentions() {
    local s=$1 p=$2 rest
    while [[ "$s" == *"$p"* ]]; do
        rest=${s#*"$p"}
        [[ -z "$rest" || "${rest:0:1}" != [A-Za-z0-9._-] ]] && return 0
        s=$rest
    done
    return 1
}

case "$tool_name" in
    Edit | Write | MultiEdit)
        file_path=$(jq -r '.tool_input.file_path // empty' <<<"$input" 2>/dev/null)
        [[ "$file_path" == *.rs && -f "$file_path" ]] || exit 0
        root=$(git -C "$(dirname "$file_path")" rev-parse --show-toplevel 2>/dev/null) || exit 0
        # Make it relative to its checkout's root so edition lookup walks
        # up inside that checkout.
        format_in "$root" "${file_path#"$root"/}"
        ;;
    *)
        command=$(jq -r '.tool_input.command // empty' <<<"$input" 2>/dev/null)
        cwd=$(jq -r '.cwd // empty' <<<"$input" 2>/dev/null)
        roots=("$project_root")
        if [[ -n "$cwd" ]]; then
            r=$(git -C "$cwd" rev-parse --show-toplevel 2>/dev/null) && roots+=("$r")
        fi
        if [[ -n "$command" ]]; then
            while IFS= read -r wt; do
                [[ "$wt" == "$project_root" ]] && continue
                if mentions "$command" "$wt" ||
                    { [[ "$wt" == "$project_root"/* ]] && mentions "$command" "${wt#"$project_root"/}"; }; then
                    roots+=("$wt")
                fi
            done < <(git -C "$project_root" worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p')
        fi
        while IFS= read -r r; do
            format_changed_in "$r"
        done < <(printf '%s\n' "${roots[@]}" | sort -u)
        ;;
esac

if ! command -v jq >/dev/null 2>&1; then
    # Printed as literal JSON, since jq isn't there to build it.
    if [[ "$input" == *.rs* ]]; then
        cat <<'EOF'
{"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": "format-rust hook: `jq` is not on PATH, so Rust files you change in a worktree are NOT auto-formatted. CI runs `cargo fmt --all -- --check`. Install jq, or run `cargo fmt --all` yourself before pushing."}}
EOF
    fi
elif [[ -n "$rustfmt_broken" ]]; then
    jq -n '{hookSpecificOutput: {hookEventName: "PostToolUse", additionalContext:
        "format-rust hook: `rustfmt --version` fails in this environment, so the Rust files you changed were NOT auto-formatted. CI runs `cargo fmt --all -- --check`. Fix PATH/toolchain (rustup component add rustfmt), or run `cargo fmt --all` yourself before pushing."}}'
fi

exit 0
