# The power fails at a random moment of saving: the file system is shut down at once, with what it had not written
# yet. (Killing a process does not show that: the system still writes what it was given.)
#   power.py <binary> <work folder> <base port> <rounds> [seed]           (Linux, as root: mounts an ext4 image)
# RESTORE=1: it fails while the world is taken back to a backup.
# MOUNT: options of the mount; the default ones are the least forgiving.
from common import *
import fcntl

IMG = WORK + '.img'
OPTIONS = os.environ.get('MOUNT', 'noauto_da_alloc,data=writeback')

def mount(): subprocess.check_call(['mount', '-o', ','.join(filter(None, ['loop', OPTIONS])), IMG, WORK])
def umount():
    for _ in range(100):
        if subprocess.run(['umount', WORK], stderr=subprocess.DEVNULL).returncode == 0: return
        time.sleep(.05)
    raise SystemExit('cannot unmount')
def cut():
    assert os.path.ismount(WORK)
    fd = os.open(WORK, os.O_RDONLY); fcntl.ioctl(fd, 0x8004587D, struct.pack('I', 2)); os.close(fd)   # EXT4_IOC_SHUTDOWN, NOLOGFLUSH

def die(s): cut(); s.kill(); s.log.close(); umount(); mount()

def main():
    os.makedirs(WORK, exist_ok=True)
    with open(IMG, 'wb') as f: f.truncate(400 << 20)
    subprocess.check_call(['mkfs.ext4', '-q', '-F', IMG]); mount(); folder(view=3)
    if os.environ.get('RESTORE'):
        restores(die); umount(); os.remove(IMG); return verdict(ROUNDS)
    s = begin(); os.sync()
    now = {'n': 1, 'lo': 1, 'player': 0}
    for r in range(1, ROUNDS + 1):
        bots = join(r, 1)
        if now['player']: came_back(s.rc, r, 'ct_0', now['player'], now['n'])
        for b in bots: b.speed = rnd.choice([0, 10, 20])
        def work():
            try:
                while True:
                    now['n'] += 1; n = now['n']; step(s.rc, n)
                    if rnd.random() < .7 and 'Saved' in ask(s.rc, 'save-all'): now['lo'] = now['player'] = n
            except (OSError, EOFError, struct.error): pass
        t = threading.Thread(target=work); t.start(); time.sleep(rnd.uniform(0, 1.5))
        if rnd.random() < .2: ask(rcon_open(), 'backup now')
        if rnd.random() < .2: os.kill(max(s.pids()), signal.SIGHUP); time.sleep(rnd.uniform(0, .8))
        sure = dict(now); cut(); s.kill(); t.join()
        for b in bots: b.stop = True
        s.log.close(); umount(); mount(); now['lo'], now['player'] = sure['lo'], sure['player']
        look(r); s = Server(); settle(s.rc); inspect(s.rc, now['lo'], now['n'], r, [])
        if len(faults) > 30: break
    s.kill(); s.log.close(); umount(); os.remove(IMG); verdict(r)
main()
