#!/bin/bash
set -eu
dir=$(cd "$(dirname "$0")" && pwd)
if [[ ! -f EduOS/lab03 ]]; then
    echo "请在含 tg-rcore-tutorial-ch5 的工程根目录执行。" >&2
    exit 1
fi
if [[ -f tg-rcore-tutorial-ch5/stride.html ]]; then
    patch="$dir/merged.patch"
else
    patch="$dir/base.patch"
fi
git apply --check "$patch"
git apply "$patch"
echo "Lab03 已应用，未提交。"
