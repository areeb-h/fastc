%% pat
shapes.Circle(r)
%% pat
shapes.Dot
%% pat
f.Missing(name:)
%% pat
(1, shapes.Rect(w, _))
%% pat
net.Denied | fs.Denied(path: p)
%% pat
shapes.Circle()
%% pat
shapes . Dot
%% pat
shapes.dot
%% pat
_.Dot
%% block
{
    x = match s {
        shapes.Circle(r) if r > 1.0 => r
        shapes.Dot => 0.0
        _ => 1.0
    }
}
%% pat
Shape.Circle(r)
%% pat
Shape.
%% pat
Shape.(r)
%% pat
Shape.match
