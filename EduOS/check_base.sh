#!/bin/bash
# 验证基础练习章节（ch3～ch8）的文件与记录一致。
# 说明：该清单只覆盖 ch3～ch8 的源码/文档/脚本，不包含构建生成的 target/ 与 Cargo.lock。
set -eu
cd "$(dirname "$0")/.."
sha256sum -c EduOS/base_sha256.txt --quiet
echo "OK: tg-rcore-tutorial-ch3/ch4/ch5/ch6/ch7/ch8 文件校验通过（未被修改）。"
echo "提示：共享 crate tg-rcore-tutorial-syscall 有一处 Rust 2024 兼容性修复，详见 EduOS/UPSTREAM.md。"
