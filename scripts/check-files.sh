#!/bin/sh
# Refuses database files, private settings and secrets among the files that git would publish.
set -eu
cd "$(dirname "$0")/.."
bad=0
files=$(git ls-files --cached --others --exclude-standard)
if echo "$files" | grep -E '(^|/)(wal\.log|server\.json|server\.log|\.env[^/]*|easydb-data/.*|.*\.(edb|easydb|pem|key))$'; then
  echo "These files must not be published." >&2
  bad=1
fi
# Real API keys, private keys and common tokens. Tests build theirs while running.
if echo "$files" | tr '\n' '\0' | xargs -0 grep -InE 'edb_[0-9a-f]{12}_[0-9a-f]{48}|BEGIN [A-Z ]*PRIVATE KEY|gh[pousr]_[A-Za-z0-9]{30}|AKIA[0-9A-Z]{16}|/home/[a-z]+/|/Users/[a-z]+/'; then
  echo "This looks like a secret or a private path." >&2
  bad=1
fi
exit $bad
