%% expr
s.byte_at(i) == '-'
%% expr
'a'
%% expr
'\x7f'.to(int) + 1
%% expr
('9' - '0').to(int)
%% expr
[' ', '\t', '\n']
%% pat
'a'
%% pat
'0'..='9'
%% pat
'a'..'z'
%% pat
'a' | 'b' | '\''
%% pat
'a'..9
%% pat
'a'..=
%% block
{
    b = s.byte_at(i)
    match b {
        '0'..='9' => digit(b)
        'a'..='z' | 'A'..='Z' | '_' => word(b)
        '\\' => escape()
        _ => other()
    }
}
%% expr
''
%% expr
'ab'
%% expr
'é'
