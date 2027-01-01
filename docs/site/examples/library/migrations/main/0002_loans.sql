CREATE TABLE loans (
    book_id INTEGER NOT NULL REFERENCES books(id),
    reader TEXT NOT NULL
) STRICT;
