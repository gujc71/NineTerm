# 로컬 WSL 안에서만 쓰는 임시 sshd(사용자 권한, 키 인증만, 127.0.0.1)와 telnetd
D=/tmp/nt-live-srv; rm -rf $D; mkdir -m 700 $D; cd $D
ssh-keygen -q -t ed25519 -N '' -f host; ssh-keygen -q -t ed25519 -N '' -f client; cp client.pub auth; chmod 600 auth
cat > conf <<C
Port 20222
ListenAddress 127.0.0.1
HostKey $D/host
AuthorizedKeysFile $D/auth
PasswordAuthentication no
UsePAM no
StrictModes no
PidFile $D/pid
Subsystem sftp internal-sftp
# 로케일이 없으면 bash가 한글 바이트를 Meta 키로 읽어 글자가 사라진다(실제 서버는 PAM이 정해 준다)
SetEnv LANG=C.UTF-8
C
cat > tel.py <<'P'
import socket,subprocess,os
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.bind(('127.0.0.1',20223)); s.listen(5)
while True:
    c,_=s.accept()
    subprocess.Popen(['/usr/sbin/telnetd','-h','-E','/bin/bash -i'],stdin=c,stdout=c,stderr=subprocess.DEVNULL); c.close()
P
cp client "$1"
python3 tel.py & exec /usr/sbin/sshd -D -e -f $D/conf
