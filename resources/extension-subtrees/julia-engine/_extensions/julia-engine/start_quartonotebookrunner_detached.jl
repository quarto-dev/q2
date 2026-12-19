# neither deno nor node can reliably launch a process that outlives them and its
# pipes (https://github.com/denoland/deno/issues/5501), so we use an indirection
# where we start the detached julia process using julia itself
julia_bin = ARGS[1]
project = ARGS[2]
julia_file = ARGS[3]
transport_file = ARGS[4]
logfile = ARGS[5]

if length(ARGS) > 5
  error("Too many arguments")
end

env = copy(ENV)
env["JULIA_LOAD_PATH"] = "@:@stdlib" # ignore the main env
cmd = `$julia_bin --startup-file=no --project=$project $julia_file $transport_file $logfile`
# Pin the detached server's working directory to the runtime dir (the directory that holds its
# own transport file and log). Without this the server inherits the *launching* render's cwd, and
# because the server is a long-lived daemon reused across renders (found through the transport
# file in the persistent user cache dir), it outlives that directory. Once the inherited cwd is
# deleted, `pwd()` inside the server throws; QuartoNotebookRunner swallows that into `wd = ""` and
# calls `relpath(path, wd)`, so every later render fails with
# `ArgumentError: startpath must be non-empty` until the server is killed by hand. The runtime dir
# lives exactly as long as the server it hosts. QuartoNotebookRunner does not use the server's cwd
# for execution: it starts each worker in the notebook's directory.
cmd = setenv(cmd, env; dir = dirname(transport_file))
# Redirect the detached server's stdout/stderr to devnull so it never inherits
# the launching process's file descriptors. Otherwise the server's early output
# (Julia startup / precompile messages, printed before quartonotebookrunner.jl
# installs its own log redirect) leaks onto the caller's output streams — and
# in embedding hosts that speak a line-framed protocol on those streams, a
# single stray line is a protocol error. quartonotebookrunner.jl still writes
# the server log to `logfile` via its internal pipe, so no diagnostics are lost.
run(pipeline(detach(cmd), stdout = devnull, stderr = devnull), wait = false)
