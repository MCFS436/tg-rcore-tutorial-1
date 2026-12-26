#!/bin/bash
# 用法：bash EduOS/lab05/run.sh [demo|regression]
set -eu
mode="${1:-demo}"
case "$mode" in
    demo|regression) ;;
    *) echo "用法：bash EduOS/lab05/run.sh [demo|regression]" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/kernel"
unset CARGO_TARGET_DIR TG_SKIP_USER_APPS
export TG_USER_DIR="$PWD/../user"
if [[ "$mode" == "regression" ]]; then
    export CHAPTER=8
    exec cargo run --features exercise
else
    export CHAPTER=lab05
    exec cargo run
fi
