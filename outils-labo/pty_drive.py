#!/usr/bin/env python3
"""Drive an interactive program through a pseudo-terminal.
usage: pty_drive.py TIMEOUT 'answer1|answer2|...' -- command args...
Each answer is sent, followed by Enter, when the program has been silent for 2 seconds.
Prints everything the program wrote (ANSI colour codes removed) and its exit code."""
import os, pty, re, select, sys, time
timeout = float(sys.argv[1]); answers = [a for a in sys.argv[2].split('|') if a != '']
cmd = sys.argv[sys.argv.index('--') + 1:]
pid, fd = pty.fork()
if pid == 0:
    os.execvp(cmd[0], cmd)
out = b''; last = time.time(); start = time.time(); code = None
while time.time() - start < timeout:
    r, _, _ = select.select([fd], [], [], 0.5)
    if r:
        try:
            data = os.read(fd, 65536)
        except OSError:
            break
        if not data:
            break
        out += data; last = time.time()
    elif answers and time.time() - last > 2:
        a = answers.pop(0); os.write(fd, a.encode() + b'\r'); out += b'\n<<< ' + a.encode() + b'\n'; last = time.time()
    done, status = os.waitpid(pid, os.WNOHANG)
    if done:
        code = os.waitstatus_to_exitcode(status); break
if code is None:
    os.kill(pid, 15); time.sleep(1)
    try:
        _, status = os.waitpid(pid, 0); code = 'timeout, then ' + str(os.waitstatus_to_exitcode(status))
    except ChildProcessError:
        code = 'timeout'
text = re.sub(r'\x1b\[[0-9;?]*[A-Za-z]', '', out.decode('utf-8', 'replace')).replace('\r', '')
print(text); print('EXIT:', code)
