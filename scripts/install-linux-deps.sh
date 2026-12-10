#!/usr/bin/env bash
# Build prerequisites for Ubuntu 24.04 x86_64. Python 3.12 and Rust are separate.
set -euo pipefail
sudo apt-get update
sudo apt-get install -y build-essential clang libclang-dev pkg-config cmake \
    libssl-dev libfontconfig1-dev libfreetype6-dev libxkbcommon-dev \
    libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev \
    libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-randr0-dev \
    libxcb-render0-dev libxcb-render-util0-dev libxcb-cursor-dev \
    libxcb-xinput-dev libxcb-xkb-dev libvulkan-dev libudev-dev \
    libasound2-dev libdbus-1-dev libgtk-3-dev libegl-dev \
    libgl-dev patchelf
