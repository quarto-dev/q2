#!/bin/bash

# PostToolUse hook: rustfmt the Rust files an agent changed.
#
# - Edit/Write: format the file named by tool_input.file_path.
# - Bash (and anything else): format the .rs files that are modified or
#   untracked in the working tree and changed since this hook last ran.
#   This catches bulk edits made with sed, perl, scripts or `git apply`,
#   which never pass through Edit/Write (GH #1618).
#
# Each file is formatted with the edition of the crate that owns it (the
# nearest Cargo.toml; `edition.workspace = true` means the workspace's),
# matching what `cargo fmt --all` does in CI. The workspace mixes 2018,
# 2021 and 2024 crates, and the edition changes both parsing (let chains)
# and style. rustfmt leaves already-formatted files untouched, so their
# mtimes don't change and nothing rebuilds.
#
# The hook never fails the tool call: a file that doesn't parse yet
# (mid-edit, conflict markers) is left alone.

input=$(cat)
tool_name=$(jq -r '.tool_name // empty' <<<"$input" 2>/dev/null)

cd "$CLAUDE_PROJECT_DIR" 2>/dev/null || exit 0
root=$(git rev-parse --show-toplevel 2>/dev/null) || exit 0
cd "$root" || exit 0

# Print the edition for the crate that owns $1 (a path relative to $root).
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

files=()
case "$tool_name" in
    Edit | Write | MultiEdit)
        file_path=$(jq -r '.tool_input.file_path // empty' <<<"$input" 2>/dev/null)
        [[ "$file_path" == *.rs && -f "$file_path" ]] || exit 0
        # Make it relative to the repo root so edition lookup walks up
        # inside the repo.
        files+=("${file_path#"$root"/}")
        ;;
    *)
        stamp="$(git rev-parse --git-path claude-format-rust.stamp)"
        # Write the new stamp *before* listing, so an edit that lands
        # while we run is picked up next time instead of being lost.
        next="$stamp.next"
        touch "$next"
        while IFS= read -r f; do
            [[ -f "$f" ]] || continue
            # Skip only files strictly older than the last run: mtimes
            # may have one-second resolution, and an edit in the same
            # second as the last run must not be missed.
            [[ -f "$stamp" && "$f" -ot "$stamp" ]] && continue
            files+=("$f")
        done < <(
            {
                git diff --name-only --diff-filter=d HEAD -- '*.rs' 2>/dev/null
                git ls-files --others --exclude-standard -- '*.rs' 2>/dev/null
            } | sort -u
        )
        mv -f "$next" "$stamp"
        ;;
esac

((${#files[@]})) || exit 0

# Run rustfmt once per edition. (No associative arrays: macOS /bin/bash
# is 3.2.)
editions=()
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

exit 0
