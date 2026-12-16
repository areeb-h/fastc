%% file
fn f(db: Db, app: App) {
    transaction db as tx {
        x = 1
    }
    n = transaction read app.db.inner as tx { 2 }
    transaction serializable db as tx {}
    transaction read as tx {}
    transaction(db, tx => 1)
    transaction = 3
    if transaction db as tx { go() }
}
%% block
{
    transaction db tx {}
}
%% block
{
    transaction db as tx
}
%% block
{
    transaction read db.1 as tx {}
}
%% expr
transaction db as tx { a } catch e => 0
%% file
fn g(db: Db, serializable: Db, snapshot: Db) {
    transaction snapshot db as tx {}
    transaction read serializable db.inner as tx { 1 }
    transaction read serializable as tx {}
    transaction snapshot as tx {}
    transaction serializable snapshot as tx {}
    transaction read snapshot as tx {}
}
%% block
{
    transaction read serializable db tx {}
}
%% file
fn f(db: Db, app: App) {
    transaction db as tx lock_timeout 2s {
        x = 1
    }
    transaction snapshot app.db as tx statement_timeout 500ms lock_timeout 1_000ms { }
    transaction read db as tx statement_timeout 1m {}
    transaction db as tx lock_timeout 24h statement_timeout 86400000ms {}
    n = transaction db as tx lock_timeout 3s { 2 }
}
%% block
{
    transaction db as tx lock_timeout 2 s {}
}
%% block
{
    transaction db as tx lock_timeout 0s {}
}
%% block
{
    transaction db as tx lock_timeout 25h {}
}
%% block
{
    transaction db as tx statement_timeout 86400001ms {}
}
%% block
{
    transaction db as tx lock_timeout 2d {}
}
%% block
{
    transaction db as tx lock_timeout 2s lock_timeout 1s {}
}
%% block
{
    transaction db as tx lock_timeout x {}
}
%% block
{
    transaction db as tx lock_timeout {}
}
%% block
{
    transaction db as tx statement_timeout 1.5s {}
}
%% block
{
    transaction db as tx lock_timeout 18446744073709551615h {}
}
%% block
{
    transaction db as tx timeout 2s {}
}
