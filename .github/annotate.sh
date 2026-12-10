#!/usr/bin/env bash
# Runs a command; when it fails, the end of its output becomes an error
# annotation, readable on the run page without signing in to see the log.
# Usage: .github/annotate.sh "Title" command args...
title="$1"; shift
set -o pipefail
if ! "$@" 2>&1 | tee step.log; then
    summary=$( (grep -E -B2 -A8 "FAIL|panicked|^error|Error:|differ|mismatch" step.log || tail -40 step.log) | head -70 | sed 's/%/%25/g' | awk '{printf "%s%%0A", $0}')
    echo "::error title=${title} failed::${summary}"
    exit 1
fi
