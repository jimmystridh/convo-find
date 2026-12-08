function convo-find() {
  local convo_file convo_dir convo_result=1
  convo_file=$(command mktemp "${TMPDIR:-/tmp}/convo-find.XXXXXXXX") || return 1
  {
    CONVO_FIND_CWD_FILE="$convo_file" command convo-find "$@"
    convo_result=$?
  } always {
    if IFS= read -r -d '' convo_dir < "$convo_file" && [[ -d "$convo_dir" ]]; then
      builtin cd -- "$convo_dir" || convo_result=1
    fi
    command rm -f -- "$convo_file"
  }
  return "$convo_result"
}
