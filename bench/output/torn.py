import sys,re
pat=re.compile(rb'^(line \d+ of the output|\d+)\n$')
n=bad=0
for l in sys.stdin.buffer:
    n+=1
    if not pat.match(l): bad+=1
print(f"lines {n} torn {bad}")
