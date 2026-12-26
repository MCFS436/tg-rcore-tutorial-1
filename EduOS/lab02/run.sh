#!/bin/bash
# 用法：bash EduOS/lab02/run.sh [demo|regression]
set -eu
mode="${1:-demo}"
case "$mode" in
    demo|regression) ;;
    *) echo "用法：bash EduOS/lab02/run.sh [demo|regression]" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/kernel"
unset CARGO_TARGET_DIR TG_SKIP_USER_APPS
export TG_USER_DIR="$PWD/../user"
export CHAPTER=4
if [[ "$mode" == "regression" ]]; then
    exec cargo run --features exercise
else
    exec cargo run
fi
