%% block
{
    rows = sql { SELECT id FROM users WHERE id = $id AND tag = $(tags[0]) }
    named = sql library {
        SELECT * FROM books -- a } brace and $x in a comment
        WHERE title = 'it''s {not} $here' /* $y */ AND "c""d" = `e`
          AND author = $book.author.name AND n = $p.0 AND $1 = $$ $z $$
          AND year > $(year - 1) AND s = $("a{b}c") AND f = $(sql { SELECT 1 })
          AND body = $tag$ $w $tag$ AND _u = $_under.score_1
    }
    empty = sql {}
    blank = sql db {   }
}
%% block
{
    if sql {
        go()
    }
    while sql and ok { step() }
    match sql {
        _ => 1
    }
    for x in sql {
        use(x)
    }
    if f(sql { SELECT 1 }) {
        go()
    }
    v = f() catch sql {
        0
    }
    w = sql
    m = sql.count()
}
%% expr
sql { SELECT $a.b.c, $(x + 1) }
%% expr
sql main { SELECT 1 } + 1
%% expr
"{sql { SELECT $x }}"
%% block
{
    x = sql { SELECT $() }
}
%% block
{
    x = sql { SELECT $(  ) }
}
%% expr
sql { SELECT $(x:>8) }
%% expr
sql { SELECT $(x:zz) }
%% expr
sql { SELECT $(1 +) }
%% expr
sql { SELECT $(a b) }
%% expr
sql { SELECT $(:>8) }
%% expr
sql { SELECT $("unclosed) }
%% expr
sql { SELECT 'unclosed }
%% type
sql
%% pat
sql { SELECT 1 }
%% expr
f(x: sql { SELECT $x })
%% block
{
    y = sql { SELECT 1
