#!/usr/bin/env python3
"""Intercambia claves públicas entre las dos máquinas.

uso: pair.py listen|connect IP_OTRA PUERTO HUELLA CLAVE_SSH USUARIO
Imprime huella, clave y usuario de la otra máquina, y un código que las dos
personas comparan para descartar que alguien se haya metido en el medio.
"""
import hashlib
import json
import re
import socket
import sys
import time

FIELDS = {
    "fp": r"([0-9a-f]{2}:){31}[0-9a-f]{2}",
    "key": r"ssh-ed25519 [A-Za-z0-9+/=]+",
    "user": r"[a-z_][a-z0-9_-]*\$?",
}
TIMEOUT = 120


def accept_peer(peer, port):
    with socket.create_server(("", port)) as server:
        server.settimeout(TIMEOUT)
        while True:
            conn, addr = server.accept()
            if addr[0] == peer:
                return conn
            print(f"Ignoro una conexión de {addr[0]}", file=sys.stderr)
            conn.close()


def connect_peer(peer, port):
    end = time.monotonic() + TIMEOUT
    while True:
        try:
            return socket.create_connection((peer, port), timeout=5)
        except OSError:
            if time.monotonic() > end:
                raise
            time.sleep(1)


def main():
    mode, peer, port, *values = sys.argv[1:]
    mine = dict(zip(FIELDS, values))
    opener = accept_peer if mode == "listen" else connect_peer
    with opener(peer, int(port)) as conn:
        conn.settimeout(TIMEOUT)
        conn.sendall((json.dumps(mine) + "\n").encode())
        theirs = json.loads(conn.makefile().readline(4096))
    for name, pattern in FIELDS.items():
        if not re.fullmatch(pattern, str(theirs.get(name, ""))):
            raise ValueError(f"dato no válido: {name}")
    pc, notebook = (mine, theirs) if mode == "listen" else (theirs, mine)
    blob = json.dumps([pc, notebook], sort_keys=True).encode()
    for name in FIELDS:
        print(theirs[name])
    print(hashlib.sha256(blob).hexdigest()[:8])


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"No se pudo vincular: {error}")
