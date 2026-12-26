#!/bin/bash
set -eu
case "${1:-}" in
    fifo|stride) ;;
    *) echo "用法：bash EduOS/lab03/run.sh fifo|stride" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/kernel"
unset CARGO_TARGET_DIR TG_SKIP_USER_APPS
export TG_USER_DIR="$PWD/../../../tg-rcore-tutorial-user"
export CHAPTER=5
exec cargo run --features "$1-trace"
