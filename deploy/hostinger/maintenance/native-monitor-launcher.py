"""Compatibility entry for hosts with an already installed Python systemd unit."""
import os
import sys

binary = "/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance"
# Keep the mode fixed, even when called manually with arbitrary arguments.
os.execv(binary, [binary, "--deployment-monitor", *sys.argv[1:]])
