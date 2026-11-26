#!/bin/sh
# Build the headless test pointer (wlr virtual pointer) next to this script.
set -e
cd "$(dirname "$0")"
wayland-scanner client-header vp.xml vp.h
wayland-scanner private-code vp.xml vp-proto.c
cc -O1 -o vp vp.c vp-proto.c $(pkg-config --cflags --libs wayland-client)
