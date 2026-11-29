# Share paths

`FilePath.new(components)` accepts one or more UTF-8 components of 1 to 255 bytes, none equal to `.` or `..` and none holding
U+0000 to U+001F, U+007F, `/` or `\`; otherwise Invalid. Paths order component by component as unsigned bytes, and a shorter
path that matches the start of a longer one comes first. `component(bytes)` validates one raw component.
`checkOrder(paths)` requires strictly ascending order with no duplicate and no path that is the prefix of another; the input
is never reordered.
