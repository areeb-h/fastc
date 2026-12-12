"""Creates bench.db: `world`, 10,000 rows of (id, randomNumber), the same every time."""
import random
import sqlite3
import sys

path = sys.argv[1] if len(sys.argv) > 1 else "bench.db"
rng = random.Random(8008)
db = sqlite3.connect(path)
db.execute("DROP TABLE IF EXISTS world")
db.execute("CREATE TABLE world (id INTEGER PRIMARY KEY, randomNumber INTEGER NOT NULL)")
db.executemany("INSERT INTO world VALUES (?, ?)", ((i, rng.randint(1, 10000)) for i in range(1, 10001)))
db.commit()
db.close()
