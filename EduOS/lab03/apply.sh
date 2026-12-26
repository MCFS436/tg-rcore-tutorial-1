#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."
lab=EduOS/lab03
src=tg-rcore-tutorial-ch5
if [[ ! -f "$src/Cargo.toml" || ! -f tg-rcore-tutorial-user/cases.toml ]]; then
    echo "请将 lab03 放在原仓库的 EduOS 目录下。" >&2
    exit 1
fi
if [[ -e "$lab/kernel" ]]; then
    echo "kernel 已存在，跳过安装。"
    exit 0
fi

tmp=$(mktemp -d "$lab/kernel.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
cp -r "$src"/{.cargo,src,build.rs,Cargo.toml,rust-toolchain.toml} "$tmp/"
patch="$lab/base.patch"
if [[ -f "$src/stride.html" ]]; then
    cp "$src/stride.html" "$tmp/"
    patch="$lab/merged.patch"
fi
git apply --check -p2 --directory="$tmp" "$patch"
git apply -p2 --directory="$tmp" "$patch"
sed -i 's|path = "\.\./tg-|path = "../../../tg-|g' "$tmp/Cargo.toml"
mv "$tmp" "$lab/kernel"
