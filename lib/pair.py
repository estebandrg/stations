#!/usr/bin/env python3
"""Encuentra a la otra máquina en la red local e intercambia claves públicas.

uso: pair.py listen|connect PUERTO LADO HUELLA CLAVE_SSH USUARIO [IP_CONOCIDA]
La PC (listen) responde a las búsquedas y la notebook (connect) pregunta por
difusión. Imprime IP, huella, clave, usuario y lado de la otra máquina, y un
código que las dos personas comparan para descartar que alguien esté en el medio.
"""
import hashlib
import json
import os
import re
import select
import socket
import sys
import time

FIELDS = {
    "fp": r"([0-9a-f]{2}:){31}[0-9a-f]{2}",
    "key": r"ssh-ed25519 [A-Za-z0-9+/=]+",
    "user": r"[a-z_][a-z0-9_-]*\$?",
    "side": r"left|right|top|bottom",
}
TIMEOUT = 300
FIND = b"stations-find"
HERE = b"stations-here"


def wait_for_peer(port):
    """PC: contesta las búsquedas hasta que alguien se conecte."""
    with socket.create_server(("", port)) as server, socket.socket(
        socket.AF_INET, socket.SOCK_DGRAM
    ) as finder:
        finder.bind(("", port))
        end = time.monotonic() + TIMEOUT
        while (left := end - time.monotonic()) > 0:
            ready, _, _ = select.select([server, finder], [], [], left)
            if finder in ready:
                data, addr = finder.recvfrom(64)
                if data == FIND:
                    finder.sendto(HERE, addr)
            if server in ready:
                return server.accept()[0]
    raise OSError("no apareció la otra máquina")


def find_peer(port, known):
    """Notebook: pregunta quién está y se conecta a quien conteste."""
    targets = [os.environ.get("STATIONS_BROADCAST", "255.255.255.255"), known]
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as finder:
        finder.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        finder.settimeout(1)
        end = time.monotonic() + TIMEOUT
        while time.monotonic() < end:
            for target in filter(None, targets):
                try:
                    finder.sendto(FIND, (target, port))
                except OSError:
                    pass  # sin red todavía: se reintenta
            try:
                data, addr = finder.recvfrom(64)
                if data == HERE:
                    return socket.create_connection((addr[0], port), timeout=5)
            except OSError:
                pass
            time.sleep(0.2)
    raise OSError("no encontré a la otra máquina en la red")


def main():
    mode, port, side, fp, key, user, *known = sys.argv[1:]
    mine = {"fp": fp, "key": key, "user": user, "side": side}
    if mode == "listen":
        conn = wait_for_peer(int(port))
    else:
        conn = find_peer(int(port), known[0] if known else "")
    with conn:
        conn.settimeout(TIMEOUT)
        conn.sendall((json.dumps(mine) + "\n").encode())
        theirs = json.loads(conn.makefile().readline(4096))
        own_ip, peer_ip = conn.getsockname()[0], conn.getpeername()[0]
    for name, pattern in FIELDS.items():
        if not re.fullmatch(pattern, str(theirs.get(name, ""))):
            raise ValueError(f"dato no válido: {name}")
    # El código cubre también las IP: un intermediario cambiaría alguna.
    pc, notebook = (mine, theirs) if mode == "listen" else (theirs, mine)
    ips = [own_ip, peer_ip] if mode == "listen" else [peer_ip, own_ip]
    blob = json.dumps([pc, notebook, ips], sort_keys=True).encode()
    print(peer_ip)
    for name in FIELDS:
        print(theirs[name])
    print(hashlib.sha256(blob).hexdigest()[:8])


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"No se pudo vincular: {error}")
