# tools-editor design

The geometry behind the interactive editors: Crop image, Crop PDF and Redact.
The page draws a picture and reports the pointer; this crate says what was
grabbed and where the area ends up.

## Scope

Does:

- Find the area and handle under a point, with a reach that suits the pointer.
- Move an area, or size it from any edge or corner, with an optional locked
  shape and a smallest size, always inside the picture.
- Draw a new area from two points, in any direction.
- Give a starting area, refit an area to a newly locked shape, and round an
  area to whole pixels.

Does not:

- Touch pixels (`tools-image`) or pages (`tools-pdf-render`).
- Keep state. Each call takes the area as it was when the drag began and the
  whole distance since, so rounding never adds up and events may be dropped.

## Public API

```rust
Stage::new(width, height) -> Option<Stage>
Area { x, y, width, height }
Handle { Move, North, NorthEast, East, SouthEast, South, SouthWest, West, NorthWest }

stage.start(ratio) -> Area
stage.contain(area) -> Area
stage.hit(&[Area], x, y, reach) -> Option<(usize, Handle)>
stage.drag(area, handle, dx, dy, ratio, min) -> Area
stage.draw(x0, y0, x1, y1, ratio) -> Area
stage.reshape(area, ratio) -> Area
stage.pixels(area) -> (x, y, width, height)
```

Units are the caller's: pixels for images, points for pages.

## Algorithms

All operations are O(1) apart from `hit`, which is linear in the number of
areas and looks at the newest first, since that one is drawn on top.

- **Sizing a corner** keeps the opposite corner still. With a locked shape the
  larger of the two requested sizes wins, then the area shrinks to fit.
- **Sizing an edge** keeps the opposite edge still. With a locked shape the
  other side grows equally both ways from its middle, up to the nearer bound.
- **Hits** test corners, then edges, then the inside. On an area smaller than
  three reaches the handles only extend outward, so it can still be moved.

## Bad input

A stage needs finite sides above zero. Other numbers that aren't finite count
as zero, a ratio that isn't above zero counts as no lock, and areas outside
the stage are pulled in. Nothing returns an error or panics.

## Tests

Known positions for every handle, and randomized drags that check three
properties: the area stays inside, keeps its smallest size, and keeps a locked
shape.
