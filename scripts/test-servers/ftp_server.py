"""Servidor FTP local descartavel para os testes E2E do Bahckup Manager."""

# Execute com: python ftp_server.py <pasta-raiz> <porta>
# Veja o README.md ao lado — a faixa de portas passivas nao e arbitraria.
import os
import sys
from pyftpdlib.authorizers import DummyAuthorizer
from pyftpdlib.handlers import FTPHandler
from pyftpdlib.servers import FTPServer

ROOT = sys.argv[1]
PORT = int(sys.argv[2])
USER = "bahman"
PASSWORD = "senha-teste"

os.makedirs(ROOT, exist_ok=True)

authorizer = DummyAuthorizer()
authorizer.add_user(USER, PASSWORD, ROOT, perm="elradfmwMT")

# Este login comeca em /casa/bahman, e nao em /, como na maioria das hospedagens.
USER_CASA = "bahman-casa"
CASA = "/casa/bahman"
os.makedirs(ROOT + CASA, exist_ok=True)
authorizer.add_user(USER_CASA, PASSWORD, ROOT, perm="elradfmwMT")


class Handler(FTPHandler):
    def on_login(self, username):
        if username == USER_CASA:
            self.fs.cwd = CASA


handler = Handler
handler.authorizer = authorizer
handler.passive_ports = range(30000, 31000)
handler.masquerade_address = "127.0.0.1"
handler.banner = "servidor de teste bahman"

server = FTPServer(("127.0.0.1", PORT), handler)
server.max_cons = 64
print("FTP pronto em 127.0.0.1:%d raiz=%s user=%s" % (PORT, ROOT, USER), flush=True)
server.serve_forever()
