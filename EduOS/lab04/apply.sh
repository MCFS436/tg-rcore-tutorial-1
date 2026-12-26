#!/bin/bash
# 安装 Lab04：复制 Ch6 基线与随章 easy-fs，应用文件生命周期补丁。
set -eu
cd "$(dirname "$0")/../.."
lab=EduOS/lab04
src=tg-rcore-tutorial-ch6
user_src=tg-rcore-tutorial-user
if [[ ! -f "$src/Cargo.toml" || ! -f "$user_src/cases.toml" ]]; then
    echo "请在原仓库的 EduOS 目录下运行本脚本。" >&2
    exit 1
fi
if [[ -e "$lab/kernel" || -e "$lab/user" ]]; then
    echo "kernel 或 user 已存在，跳过安装。需要重装时先删除这两个目录。" >&2
    exit 0
fi

tmpk=$(mktemp -d "$lab/kernel.XXXXXX")
tmpu=$(mktemp -d "$lab/user.XXXXXX")
trap 'rm -rf "$tmpk" "$tmpu"' EXIT
cp -r "$src"/{.cargo,src,build.rs,Cargo.toml,rust-toolchain.toml,tg-rcore-tutorial-easy-fs} "$tmpk/"
git apply --check -p2 --directory="$tmpk" "$lab/base.patch"
git apply -p2 --directory="$tmpk" "$lab/base.patch"
sed -i 's|path = "\.\./tg-|path = "../../../tg-|g' "$tmpk/Cargo.toml"

cp -r "$user_src"/. "$tmpu/"
rm -rf "$tmpu/target" "$tmpu/Cargo.lock"
sed -i 's|path = "\.\./tg-|path = "../../../tg-|g' "$tmpu/Cargo.toml"
cp "$lab/user_src/cases.toml" "$tmpu/cases.toml"
cp "$lab/user_src/initproc.rs" "$tmpu/src/bin/initproc.rs"
cp "$lab/user_src/lab04_filelife.rs" "$tmpu/src/bin/lab04_filelife.rs"

mv "$tmpk" "$lab/kernel"
mv "$tmpu" "$lab/user"
echo "Lab04 安装完成：bash EduOS/lab04/run.sh"
