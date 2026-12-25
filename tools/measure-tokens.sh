#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# The Researcher. Copyright (c) 2026 LudaLunizz
#
# Count what converting a library saves, with Anthropic's count_tokens endpoint: for every
# document, the tokens of the original as an agent would read it (HTML, Markdown or text as
# text, a PDF as a document) against the tokens of the plain-text copy the researcher makes.
# This is the measurement behind the table in the README ("What it saves"); run it on the
# made-up example library, or on your own research, and compare.
#
# Usage: tools/measure-tokens.sh LIBRARY [--model ID] [--limit N]
#
#   LIBRARY     a folder of .html, .md, .txt and .pdf files (try examples/library)
#   --model ID  the model whose tokenizer counts (default claude-sonnet-5-5, the one the README
#               table used; counts are model-specific)
#   --limit N   only the first N documents
#
# Needs: ANTHROPIC_API_KEY, curl, jq, and the researcher program (on PATH, or RESEARCHER=/path).
# The endpoint counts tokens and does not generate anything; it has its own rate limit.
#
# WHAT LEAVES YOUR MACHINE: the text of every counted document (and PDFs, base64) is sent to the
# Anthropic API. Run it on a library you are fine sending there. The researcher itself runs
# with a throwaway config and data folder, so your own settings and saved choices are untouched
# and nothing is written to the usage log.
set -euo pipefail

usage() { sed -n '5,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit "${1:-2}"; }

model=claude-sonnet-5-5
limit=0
lib=
while [ $# -gt 0 ]; do
  case $1 in
    --model) model=${2:?--model needs an id}; shift 2 ;;
    --limit) limit=${2:?--limit needs a number}; shift 2 ;;
    -h|--help) usage 0 ;;
    -*) echo "unknown option $1" >&2; usage ;;
    *) [ -z "$lib" ] || usage; lib=$1; shift ;;
  esac
done
[ -n "$lib" ] && [ -d "$lib" ] || { echo "give a library folder" >&2; usage; }
: "${ANTHROPIC_API_KEY:?set ANTHROPIC_API_KEY}"
command -v jq >/dev/null || { echo "jq is not installed" >&2; exit 1; }
command -v curl >/dev/null || { echo "curl is not installed" >&2; exit 1; }
bin=${RESEARCHER:-$(command -v researcher || true)}
[ -x "$bin" ] || { echo "researcher is not on PATH (or set RESEARCHER=/path/to/researcher)" >&2; exit 1; }
base=${ANTHROPIC_BASE_URL:-https://api.anthropic.com}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
lib=$(cd "$lib" && pwd)

# The researcher with its own throwaway folders: nothing of yours is read or written.
export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache"
unset RESEARCHER_LIBRARY RESEARCHER_NO_POPUP
"$bin" --library "$lib" --out "$work/text" --sync >"$work/sync.log" 2>&1 || {
  cat "$work/sync.log" >&2
  echo "the researcher could not convert the library" >&2
  exit 1
}
index=$work/text/.index.json
[ -f "$index" ] || { echo "no documents found in $lib" >&2; exit 1; }

# count_tokens FILE_WITH_JSON_CONTENT -> prints input_tokens. $1 is a JSON file holding the
# "content" of the one user message. Retries a rate limit (429) a few times.
count() {
  local code try=0
  # the request goes from a file: a PDF's base64 is far over the 128 KiB one argument may hold
  jq -c --arg m "$model" '{model: $m, messages: [{role: "user", content: .}]}' "$1" >"$work/body.json"
  while :; do
    code=$(curl -sS -o "$work/resp.json" -w '%{http_code}' "$base/v1/messages/count_tokens" \
      -H "x-api-key: $ANTHROPIC_API_KEY" -H "anthropic-version: 2023-06-01" \
      -H "content-type: application/json" --data-binary @"$work/body.json")
    if [ "$code" = 200 ]; then
      jq -er '.input_tokens' "$work/resp.json"
      return 0
    fi
    try=$((try + 1))
    if [ "$code" = 429 ] && [ "$try" -le 4 ]; then sleep $((try * 15)); continue; fi
    echo "count_tokens answered $code: $(jq -r '.error.message // .' "$work/resp.json" 2>/dev/null | head -c 300)" >&2
    return 1
  done
}

# the tokens of a text file as a user message
count_text() { jq -Rs . <"$1" >"$work/content.json"; count "$work/content.json"; }

# the tokens of a PDF as a document block
count_pdf() {
  base64 -w0 "$1" | jq -Rs '[{type: "document", source: {type: "base64", media_type: "application/pdf", data: .}}]' \
    >"$work/content.json"
  count "$work/content.json"
}

printf '%-44s %9s %9s %9s %8s\n' document original text pdf chars/tok
printf '%-44s %9s %9s %9s %8s\n' -------- -------- ---- --- --------
tot_orig=0 tot_text=0 tot_pdf_text=0 tot_pdf=0 tot_chars=0 tot_text_n=0 n=0 n_pdf=0
while IFS=$'\t' read -r id file src; do
  [ "$limit" -gt 0 ] && [ "$n" -ge "$limit" ] && break
  copy=$work/text/$file
  [ -s "$copy" ] && [ -f "$src" ] || continue
  # the copy is "SOURCE: path", a blank line, then the text
  tail -n +3 "$copy" >"$work/body.txt"
  [ -s "$work/body.txt" ] || continue
  text_tok=$(count_text "$work/body.txt")
  case ${src,,} in
    *.pdf) orig_tok=$(count_pdf "$src") ;;
    *) [ -s "$src" ] || continue; orig_tok=$(count_text "$src") ;;
  esac
  # a PDF of the same document next to an HTML or Markdown original
  pdf_tok=-
  stem=${src%.*}
  for ext in pdf PDF; do
    if [ "${src,,}" != "${stem,,}.pdf" ] && [ -f "$stem.$ext" ]; then
      pdf_tok=$(count_pdf "$stem.$ext")
      tot_pdf=$((tot_pdf + pdf_tok)); tot_pdf_text=$((tot_pdf_text + text_tok)); n_pdf=$((n_pdf + 1))
      break
    fi
  done
  chars=$(LC_ALL=C.UTF-8 wc -m <"$work/body.txt")
  cpt=$(awk -v c="$chars" -v t="$text_tok" 'BEGIN { printf "%.2f", t ? c / t : 0 }')
  printf '%-44.44s %9d %9d %9s %8s\n' "$id" "$orig_tok" "$text_tok" "$pdf_tok" "$cpt"
  tot_orig=$((tot_orig + orig_tok)); tot_text=$((tot_text + text_tok)); tot_chars=$((tot_chars + chars))
  n=$((n + 1))
done < <(jq -r 'to_entries | map(select(.value.failed == null and .value.file != null)) | sort_by(.key)[] | [.key, .value.file, .value.src] | @tsv' "$index")

[ "$n" -gt 0 ] || { echo "nothing to count" >&2; exit 1; }
echo
awk -v n="$n" -v o="$tot_orig" -v t="$tot_text" -v ch="$tot_chars" -v np="$n_pdf" -v p="$tot_pdf" -v pt="$tot_pdf_text" -v m="$model" '
BEGIN {
  printf "model %s, %d documents\n", m, n
  printf "original (as read without the researcher): %d tokens\n", o
  printf "converted text:                            %d tokens\n", t
  printf "  -> the text is %.1f%% of the original (%.2fx the original costs what the text costs)\n", 100 * t / o, o / t
  printf "  -> %.2f characters per token over the converted text\n", ch / t
  if (np > 0)
    printf "%d of them also exist as PDF: %d tokens as PDF against %d as text = %.2fx\n", np, p, pt, p / pt
}'
echo "(counts are for this model's tokenizer; other models count differently)"
