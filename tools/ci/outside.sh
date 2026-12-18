# Sourced by the live probes in tools/ci (not run on its own).
#
# The rule every probe follows: an outside server that times out, can't be reached,
# or answers 429 or 5xx is out right now. That is printed as SKIP, not failed, because
# it says nothing about the data or about this app. A probe fails only when most of
# what it checks is out at once (then the runner's own network is the likely cause),
# or when a server answers and the answer is wrong: a body that isn't the expected
# picture or data, a parse error, or any other status such as 404.

OUT_CHECKED=0
OUT_SKIPPED=0

# The HTTP status in what curl printed with -w '%{http_code} ...' (curl's own error
# text, if any, comes on the lines before it). 000 means no answer at all.
out_code() { printf '%s\n' "$1" | tail -n 1 | awk '{print $1}'; }

# True when that status means "the server is out now": no answer, 429 or 5xx.
out_now() {
  local c
  c=$(out_code "$1")
  [ -z "$c" ] || [ "$c" = 000 ] || [ "$c" = 429 ] || [ "${c:0:1}" = 5 ]
}

# Counts one thing checked.
out_checked() { OUT_CHECKED=$((OUT_CHECKED + 1)); }

# Prints a SKIP line and counts it: skip <name> <why>
out_skip() {
  echo "SKIP $1: the server was out from here ($(printf '%s' "$2" | tr '\n' ' ' | head -c 160))"
  OUT_SKIPPED=$((OUT_SKIPPED + 1))
}

# Prints the tally; returns 1 when more than half of what was checked was out.
out_verdict() { # probe name
  echo "$1: $OUT_CHECKED checked, $OUT_SKIPPED out from here (SKIP)"
  if [ "$OUT_CHECKED" -gt 0 ] && [ $((OUT_SKIPPED * 2)) -gt "$OUT_CHECKED" ]; then
    echo "$1: most servers were out at once: treating that as a network problem on this runner"
    return 1
  fi
  return 0
}

# One fetch into a file, asked once more after 15 s when the server is out.
# out_get <file> <label> <curl args and url...>
# Prints "<label>: status <code> bytes <n> type <t> time <s>"; returns 0 when the
# server answered (any status that isn't "out"), 2 after printing SKIP when it was
# out twice. Counts one thing checked either way.
out_get() {
  local file=$1 label=$2 info try
  shift 2
  out_checked
  for try in 1 2; do
    info=$(curl -sS -o "$file" -w 'status %{http_code} bytes %{size_download} type %{content_type} time %{time_total}s' "$@" 2>&1)
    echo "  $label: $(printf '%s' "$info" | tr '\n' ' ')"
    out_now "$(printf '%s\n' "$info" | tail -n 1 | sed 's/^status //')" || return 0
    [ "$try" = 1 ] && sleep ${OUT_SLEEP:-15}
  done
  out_skip "$label" "$info"
  return 2
}
