"""Servidor SFTP local descartavel para os testes E2E do Bahckup Manager.

Baseado no exemplo stub do paramiko: serve uma pasta real do disco por SFTP,
com autenticacao por senha.
"""
import base64
import hashlib
import os
import socket
import sys
import threading

import paramiko

ROOT = os.path.abspath(sys.argv[1])
PORT = int(sys.argv[2])
USER = "bahman"
PASSWORD = "senha-teste"

os.makedirs(ROOT, exist_ok=True)


class StubServer(paramiko.ServerInterface):
    def check_auth_password(self, username, password):
        if username == USER and password == PASSWORD:
            return paramiko.AUTH_SUCCESSFUL
        return paramiko.AUTH_FAILED

    def check_channel_request(self, kind, chanid):
        return paramiko.OPEN_SUCCEEDED

    def get_allowed_auths(self, username):
        return "password"


class StubSFTPHandle(paramiko.SFTPHandle):
    def stat(self):
        try:
            return paramiko.SFTPAttributes.from_stat(os.fstat(self.readfile.fileno()))
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)

    def chattr(self, attr):
        return paramiko.SFTP_OK


class StubSFTPServer(paramiko.SFTPServerInterface):
    def _realpath(self, path):
        # Impede escapar da raiz via ".." ou caminho absoluto.
        p = os.path.normpath(os.path.join(ROOT, path.lstrip("/")))
        if not (p == ROOT or p.startswith(ROOT + os.sep)):
            return ROOT
        return p

    def list_folder(self, path):
        p = self._realpath(path)
        try:
            out = []
            for fname in os.listdir(p):
                attr = paramiko.SFTPAttributes.from_stat(os.stat(os.path.join(p, fname)))
                attr.filename = fname
                out.append(attr)
            return out
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)

    def stat(self, path):
        try:
            return paramiko.SFTPAttributes.from_stat(os.stat(self._realpath(path)))
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)

    def lstat(self, path):
        try:
            return paramiko.SFTPAttributes.from_stat(os.lstat(self._realpath(path)))
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)

    def open(self, path, flags, attr):
        p = self._realpath(path)
        try:
            binary_flag = getattr(os, "O_BINARY", 0)
            fd = os.open(p, flags | binary_flag, attr.st_mode if attr and attr.st_mode is not None else 0o666)
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)

        if (flags & os.O_CREAT) and attr is not None:
            attr._flags &= ~attr.FLAG_PERMISSIONS
            paramiko.SFTPServer.set_file_attr(p, attr)

        acc = flags & (os.O_RDONLY | os.O_WRONLY | os.O_RDWR)
        if acc == os.O_RDONLY:
            mode = "rb"
        elif acc == os.O_WRONLY:
            mode = "ab" if flags & os.O_APPEND else "wb"
        else:
            mode = "a+b" if flags & os.O_APPEND else "r+b"

        try:
            f = os.fdopen(fd, mode)
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)

        handle = StubSFTPHandle(flags)
        handle.filename = p
        handle.readfile = f
        handle.writefile = f
        return handle

    def remove(self, path):
        try:
            os.remove(self._realpath(path))
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)
        return paramiko.SFTP_OK

    def rename(self, oldpath, newpath):
        try:
            os.replace(self._realpath(oldpath), self._realpath(newpath))
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)
        return paramiko.SFTP_OK

    def mkdir(self, path, attr):
        p = self._realpath(path)
        try:
            os.mkdir(p)
            if attr is not None:
                paramiko.SFTPServer.set_file_attr(p, attr)
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)
        return paramiko.SFTP_OK

    def rmdir(self, path):
        try:
            os.rmdir(self._realpath(path))
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)
        return paramiko.SFTP_OK

    def chattr(self, path, attr):
        try:
            paramiko.SFTPServer.set_file_attr(self._realpath(path), attr)
        except OSError as e:
            return paramiko.SFTPServer.convert_errno(e.errno)
        return paramiko.SFTP_OK


def atender(conn, host_key):
    try:
        t = paramiko.Transport(conn)
        t.add_server_key(host_key)
        t.set_subsystem_handler("sftp", paramiko.SFTPServer, StubSFTPServer)
        t.start_server(server=StubServer())
        chan = t.accept(30)
        if chan is None:
            t.close()
            return
        while t.is_active():
            t.join(1)
    except Exception as e:
        print("sessao encerrada: %r" % (e,), flush=True)


def main():
    # Chave de host persistente. Gerada a cada partida, ela invalidava o known_hosts.json
    # do ambiente de teste e o e2e_cloud_sftp morria com `UnknownKey` antes do primeiro
    # backup -- parecia bug do app e nao era.
    key_path = os.path.join(os.path.dirname(ROOT) or ".", "sftp-host-key")
    if os.path.exists(key_path):
        host_key = paramiko.RSAKey(filename=key_path)
    else:
        host_key = paramiko.RSAKey.generate(2048)
        host_key.write_private_key_file(key_path)
    fp = "SHA256:" + base64.b64encode(hashlib.sha256(host_key.asbytes()).digest()).decode().rstrip("=")
    print("chave de host: %s  (%s)" % (fp, key_path), flush=True)
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    sock.bind(("127.0.0.1", PORT))
    sock.listen(64)
    print("SFTP pronto em 127.0.0.1:%d raiz=%s user=%s" % (PORT, ROOT, USER), flush=True)
    while True:
        conn, _ = sock.accept()
        threading.Thread(target=atender, args=(conn, host_key), daemon=True).start()


main()
