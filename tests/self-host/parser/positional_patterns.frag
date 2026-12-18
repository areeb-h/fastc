%% block
{
    Point(x, y) = p
    Line(from:, to: Point(_, top)) = l
    (Point(a, b), (c, Size(w: width, h:))) = v
    mut Point(cx, cy) = Point(1, 2)
    mut (Box(inner), n) = pair
    for Point(x, y) in points {
        print(x)
    }
    for (i, Rect(w:, h: _)) in rects.enumerate() {
        print(i)
    }
}
%% block
{
    Point(0, y) = p
}
%% block
{
    Point(...q) = p
}
%% block
{
    Point() = p
}
%% block
{
    Box[int](v) = b
}
%% block
{
    Point(x, y) += p
}
%% block
{
    (Point(x, y), xs[0]) = (p, q)
}
%% block
{
    mut Point(xs[0], y) = p
}
%% block
{
    mut Point(f(), y) = p
}
%% block
{
    mut Point(x, y): Point = p
}
%% block
{
    f(x) = 1
}
%% block
{
    Point(x: Size(w, _), y:) = p
}
