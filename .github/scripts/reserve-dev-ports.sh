#!/bin/sh
# Keeps the ports of deploy/compose/compose.dev.yml for it, on a runner of GitHub Actions.
#
# They are in the range where Linux takes a port at random for an outgoing connection
# (net.ipv4.ip_local_port_range, 32768 to 60999): one that has just taken 55432 makes `make up` fail with
# "address already in use". A reserved port is never taken at random; a program that asks for it by its
# number still gets it.
set -eu

ports=55432,53025,53143,53080
already=$(sysctl -n net.ipv4.ip_local_reserved_ports)
sudo sysctl -w "net.ipv4.ip_local_reserved_ports=${already:+$already,}$ports"
