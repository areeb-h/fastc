import math
total = 0.0
for i in range(10000000):
    x = (i % 1024) / 8.0 - 64.0
    total = total + math.floor(x) + math.ceil(x) + math.trunc(x)
print(int(total))
