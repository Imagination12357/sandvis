# SandVis — Implementation Specification

## 0. Project overview

### 0.1. Name

- Official name: **SandVis**
- Repository: `sandvis`
- Rust library crate: `sandvis`
- CLI executable: `sandvis`

Use the lowercase name in case-insensitive contexts or where lowercase names are required.

### 0.2. Purpose

SandVis is a Rust tool that turns hierarchical musical meter into silent video.

It divides musical time into layers and highlights the divisions active at each instant.

It works without analyzing audio waveforms, frequencies, or volume.

The video follows the musical structure the user writes.

SandVis has two interfaces.

1. **Rust library** for parsing, compilation, time resolution, layout, and video generation from Rust programs.
2. **CLI** for generating video from JSON or YAML scores.

The CLI calls the library. The library provides the core features independently.

### 0.3. Design principles

**Dumb on purpose.**

SandVis preserves the structure the user writes, including divisions it could infer or simplify.

The following rules make that explicit.

- Treat each written Rhythm independently.
- Keep matching structures or rectangles in separate Rhythms distinct.
- Preserve explicit Groups and their nesting.
- Use the written structure to determine meter, depth, and Rhythm count.
- Reject ambiguous input and invariant violations with an error.
- Preserve the user's hierarchy wherever possible.
- Share only the Root and Leaves. Each Rhythm owns its other structures.

Performance optimizations must preserve these rules.

---

# 1. Core concepts

## 1.1. Score

A Score represents the musical structure of the entire video.

It contains an ordered sequence of Scenes.

The Score's `measures` sequence defines the order.

Scores contain no audio files or pitched notes.

## 1.2. Scene

**Each object in the Score's `measures` sequence defines exactly one Scene.**

A Scene has these elements.

- One or more Rhythms
- A shared Root
- Shared Leaves
- BPM
- Unit
- Repeat

Each Scene occupies a distinct time interval.

Each Scene gets its own Scene ID.

A Scene can span more or less than one conventional measure. The input field is named `measures`, and the internal model calls its entries Scenes.

Two entries in `measures` define separate Scenes even when their contents match.

The `repeat` count replays the same Scene and keeps its ID.

## 1.3. Rhythm

A Rhythm describes how to divide a Scene's time interval into layers.

A Scene may contain several Rhythms.

Rhythms follow these rules.

1. Each Rhythm has its own tree.
2. All Rhythms in a Scene have the same total length.
3. They share the same Unit timeline.
4. They share the Root and Leaves.
5. Each Rhythm owns its intermediate divisions.

The input string determines Rhythm order.

Draw the first Rhythm at the top and the last at the bottom.

## 1.4. Unit

A Unit is the smallest time division shared by all Rhythms.

Each Leaf occupies exactly one Unit.

All Leaves have the same duration.

The Scene's BPM and `unit` determine that duration.

## 1.5. Root and Leaves

Let \(L\) be the Scene's length in Units.

Every Scene has two shared layers.

- Root, one interval of length \(L\)
- Leaves, \(L\) intervals of length 1

Draw the Root on the top layer.

Draw the Leaves on the bottom layer.

**All Rhythms in the Scene share these two layers.**

Keep these layers separate from Rhythm nodes.

---

# 2. Input format

## 2.1. Score structure

JSON and YAML scores use the same structure. Use the `.yaml` or `.yml` extension for a YAML file. The example below uses JSON.

```json
{
  "title": "Example",
  "measures": [
    {
      "rhythm": "((3 3 3 3) (2 3 3 3))",
      "bpm": 120,
      "unit": "1/8",
      "repeat": 2
    },
    {
      "rhythm": "((2 3) (2 3));((3 2) (3 2))",
      "bpm": 150
    },
    {
      "rhythm": "(1 (1 1));((1 1) 1)",
      "unit": "1/16"
    }
  ]
}
```

The `title` field is optional metadata.

The `measures` sequence is required and must contain at least one entry.

Each entry in `measures` is a Scene object.

Every Scene must contain a `rhythm` string.

## 2.2. Scene properties

| Property | Type | Required | Inherited | Meaning |
|---|---|---|---|---|
| `rhythm` | String | Yes | No | Lisp-like Rhythm DSL |
| `bpm` | Positive number | In the first Scene | Yes | Quarter notes per minute |
| `unit` | Positive rational string | In the first Scene | Yes | Note duration of one Leaf |
| `repeat` | Positive integer | No | No | Number of times to play the Scene |

### BPM

BPM always counts **quarter notes per minute**.

At 120 BPM, a quarter note lasts 0.5 seconds.

The quarter note is the fixed reference for BPM.

BPM must be finite and greater than zero. Both formats accept unquoted decimal or exponent notation. The timeline retains the precision of the written number.

### Unit

The `unit` value expresses a rational note duration with a whole note equal to 1.

Examples

- `"1/4"` is a quarter note.
- `"1/8"` is an eighth note.
- `"1/16"` is a sixteenth note.

SandVis treats the value as a positive rational number.

Use a positive numerator and denominator. The denominator can be any positive integer within the implementation's limits.

### Repeat

The `repeat` count applies to the whole Scene.

All Rhythms in the Scene repeat together.

The default repeat count is 1.

Reject zero and negative counts.

The next Scene does not inherit the repeat count.

## 2.3. Inheritance

The `bpm` and `unit` fields inherit the effective values of the preceding Scene.

The first Scene must specify both.

Example

```json
{
  "measures": [
    {
      "rhythm": "(3 3)",
      "bpm": 120,
      "unit": "1/8",
      "repeat": 4
    },
    {
      "rhythm": "(3 3)",
      "bpm": 140
    },
    {
      "rhythm": "(3 3)",
      "unit": "1/16",
      "repeat": 2
    },
    {
      "rhythm": "(3 3)"
    }
  ]
}
```

Effective values

| Scene | BPM | Unit | Repeat |
|---|---|---|---|
| 1 | 120 | 1/8 | 4 |
| 2 | 140 | 1/8 | 1 |
| 3 | 140 | 1/16 | 2 |
| 4 | 140 | 1/16 | 1 |

Resolve inheritance once, in definition order.

Replaying a Scene does not update inherited values.

BPM and Unit take effect at the start of the Scene and stay constant until it ends.

---

# 3. Rhythm DSL

## 3.1. Building blocks

Write each Rhythm in a small Lisp-like DSL.

The DSL has two building blocks.

1. `Unit` is an element of length 1.
2. `Group` is an ordered tree node with one or more children.

An integer \(n>1\) is shorthand for this structure.

\[
n\equiv(\underbrace{1\ 1\ \cdots\ 1}_{n\text{ units}})
\]

For example,

```lisp
3
```

expands to

```lisp
(1 1 1)
```

and

```lisp
(2 3)
```

expands to

```lisp
((1 1) (1 1 1))
```

The number determines how many Units appear in the Group.

**Every Unit has length 1.**

## 3.2. Grammar

Conceptual EBNF

```ebnf
signature = rhythm, { ";", rhythm };

rhythm    = node;

node      = integer
          | "(", node, { whitespace?, node }, ")";

integer   = positive_decimal_integer;
```

The implementation may choose how to tokenize the input.

Whitespace between an integer and a parenthesis, or between adjacent parentheses, is optional.

Spaces and line breaks are allowed.

Valid expressions

```lisp
1
3
(1 1)
(2 3)
((2 3) (2 3))
((2 3)(2 3))
```

Invalid expressions

```lisp
()
(1 ())
0
(0 3)
(-1 3)
(1.5 2)
```

Reject empty Groups, zero, negative numbers, and decimal numbers.

The DSL has no Lisp function calls, variables, evaluation, macros, or string literals.

Its scope is Rhythm notation.

## 3.3. Parentheses

Parentheses create an explicit Group.

These expressions describe different trees.

```lisp
1
(1)
((1))
(((1)))
```

Each has length 1, but the number of Groups differs.

Compare the next two expressions.

```lisp
2
(2)
```

The outer parentheses add one Group level.

The number `2` is shorthand for `(1 1)`.

The expression `(2)` is shorthand for `((1 1))`.

The Compiler preserves explicit Groups and their nesting.

A Group with one child can add a layer without adding a horizontal division. Some distinct expressions therefore produce the same rectangle layout.

Their structures remain distinct.

## 3.4. Multiple Rhythms

Separate Rhythms with a top-level semicolon (`;`).

Example

```lisp
(1 (1 1));((1 1) 1)
```

This Scene contains two Rhythms.

Semicolons are allowed only at the top level.

Invalid examples

```lisp
(1;2)
(1 1); 
;(1 1)
(1 1);;(1 1)
```

A semicolon separates Rhythms. It does not start a Lisp comment.

A Scene needs at least one Rhythm.

Write a single Rhythm without a semicolon or array syntax.

The `rhythm` field remains a single string when it contains multiple Rhythms.

## 3.5. Rhythm length

Define the length \(L(v)\) of a node as follows.

\[
L(1)=1
\]

\[
L(\operatorname{Group}(v_1,\ldots,v_n))
=\sum_{i=1}^{n}L(v_i)
\]

For integer shorthand,

\[
L(n)=n
\]

For Rhythms \(R_1,\ldots,R_k\) in one Scene,

\[
\boxed{L(R_1)=L(R_2)=\cdots=L(R_k)}
\]

These lengths must match.

Example

```lisp
(2 2 2);(3 3)
```

Both Rhythms have length 6, so the expression is valid.

Here is an invalid expression.

```lisp
(2 3);(2 2)
```

Its Rhythms have lengths 5 and 4.

Use each Rhythm's written length.

Fail compilation when the lengths differ.

---

# 4. Visualization model

## 4.1. Basic structure

SandVis draws Rhythm trees as stacked intervals.

Each node becomes a rectangle covering its time interval.

The horizontal axis represents time.

The vertical axis represents subdivision depth.

Each rectangle's width is proportional to its length in Units.

A Scene forms this sandwich.

```text
SHARED_ROOT

RHYTHM_1
  Layer 1
  Layer 2
  ...

RHYTHM_2
  Layer 1
  Layer 2
  ...

...

RHYTHM_N
  Layer 1
  Layer 2
  ...

SHARED_LEAVES
```

Draw the Root once per Scene.

Draw the Leaves once per Scene.

Build each Rhythm's intermediate layers independently and stack them in declaration order.

## 4.2. Subdivisions

For a Rhythm of length \(L\), the layers are as follows.

Top layer

\[
[L]
\]

Intermediate layers

\[
P_1 \preceq P_2 \preceq \cdots \preceq P_k
\]

Bottom layer

\[
[\underbrace{1,1,\ldots,1}_{L\text{ units}}]
\]

Each \(P_i\) partitions the full interval. Each successive layer keeps the preceding partition or divides it further.

Every layer covers exactly \(L\) Units.

Intervals in the same layer must have no gaps or overlaps.

Rectangles from different Rhythms may cover the same interval.

## 4.3. Shared layers and Rhythm nodes

The shared Root and Leaves are distinct from nodes in a Rhythm's AST.

A Rhythm that directly contains `1` still gets a separate intermediate rectangle for it.

Example

```lisp
(1 (1 1));((1 1) 1)
```

Visualization

```text
[         3         ]  Shared Root

[ 1 ][      2      ]  Rhythm 1

[      2      ][ 1 ]  Rhythm 2

[ 1 ][ 1 ][ 1 ]       Shared Leaves
```

The first `1` in Rhythm 1 and the first `1` in the bottom layer are distinct logical rectangles.

The final `1` in Rhythm 2 is likewise distinct from its Leaf.

Keep both rectangles in each case.

---

# 5. Uneven trees and rectangle extension

## 5.1. Uneven depth

Leaves can appear at different depths in a tree.

Example

```lisp
((3 3) (2 (2 2)))
```

Expanded form

```lisp
(((1 1 1) (1 1 1)) ((1 1) ((1 1) (1 1))))
```

Some branches reach their final division earlier than others.

The shared Leaves must all occupy the same bottom row.

Extend the intermediate rectangles where subdivision stops early.

## 5.2. Extension rule

**Extend a rectangle that stops subdividing through the last intermediate layer of its Rhythm.**

Extension changes the rectangle's height.

The full extended rectangle has one Node ID.

A Group or a Unit can be extended.

### Terminal Group

A Group whose children are all Units has no further intermediate divisions.

Extend its rectangle through the last intermediate layer.

The shared Leaves show its child Units. Skip the extra intermediate row of those same Units.

### Direct Unit

A Unit can appear beside siblings with deeper subdivisions.

Example

```lisp
(1 ((1 1)))
```

The first Unit stops while the other branches continue subdividing.

Extend the first Unit's **intermediate rectangle** downward.

Keep its shared Leaf separate at the bottom.

## 5.3. Rendering rules

Apply these rules in order.

1. Parse each Rhythm into an ordered tree.
2. Handle the top AST node separately from the shared Root.
3. If the top node is a Group, make its children the first intermediate layer of rectangles.
4. If the top node is a Unit, create one intermediate rectangle of length 1.
5. Continue subdividing a Group on the next layer when any child is a Group.
6. Stop subdividing an intermediate Group when all children are Units.
7. A Direct Unit has no further subdivisions.
8. Extend each terminal intermediate rectangle through the last intermediate layer of that Rhythm.
9. Place the shared Leaves on their own bottom layer.

Always create intermediate rectangles for the top Group's children, even when all children are Units.

Every Rhythm therefore has at least one intermediate layer.

## 5.4. Example

Input

```lisp
((3 3) (2 (2 2)))
```

Logical layout

```text
[                  12                  ] Root

[          6         ][         6      ]

[    3    ][    3    ][ 2 ][      4    ]
[    3    ][    3    ][ 2 ][ 2  ][  2  ]
    ↑          ↑        ↑
    Area filled by extending existing rectangles downward

[1][1][1][1][1][1][1][1][1][1][1][1] Leaves
```

Across the two intermediate rows, each repeated 3, 3, and 2 represents a single tall rectangle with one ID.

Extension creates no extra nodes.

## 5.5. Formal definition

Suppose the top node of the original AST is a Group.

Start at its children at depth 1. The top Group itself produces no intermediate rectangle.

Generate intermediate rectangles according to these rules.

- A Group with at least one Group child produces a nonterminal rectangle. Continue generating rectangles for its children.
- A Group with only Unit children produces a terminal rectangle.
- A Unit produces a terminal rectangle.
- Always generate the first intermediate layer from the top Group's children, regardless of the terminal rules.
- A top-level Unit produces its own intermediate rectangle.

Let \(K\) be the maximum depth of the resulting intermediate rectangles.

A nonterminal rectangle at depth \(d\) has logical height 1.

A terminal rectangle has logical height

\[
h=K-d+1
\]

The height includes the rectangle's starting row.

Each Rhythm therefore has exactly \(K\) intermediate rows.

Direct Units and Terminal Groups need no separate rendering types.

## 5.6. Single-child Groups and minimum depth

All these inputs are valid.

```lisp
1
(1)
((1))
(((1)))
2
(2)
```

Retain explicit Groups in the original AST.

Give the Root and Leaves their own layers and reserve at least one intermediate row.

Keep Groups that produce intermediate rectangles distinct. The shared Root can stand in for the top Group and the shared Leaves can show the final division into Units, so a pair of parentheses does not always add a row.

Apply these rules while preserving the original tree.

---

# 6. Rhythm independence

## 6.1. Separate intermediate layers

Keep intermediate rectangles from different Rhythms separate.

This applies even when their ranges, lengths, and place in the hierarchy match.

Example

```lisp
((2 3) (2 3));((3 2) (3 2))
```

Visualization

```text
[                  10                  ] Root

[         5         ][        5        ] Rhythm 1
[   2    ][    3    ][   2    ][   3    ]

[         5         ][        5        ] Rhythm 2
[    3    ][   2    ][    3    ][  2    ]

[1][1][1][1][1][1][1][1][1][1] Leaves
```

The two Rhythms each have a separate 5+5 layer.

They get independent Node IDs.

This input describes a different structure.

```lisp
((2 3) (2 3));(3 2 3 2)
```

The second Rhythm has no 5+5 layer.

The video's height in rows and its hierarchy therefore differ.

The two expressions produce different structures.

## 6.2. Disallowed optimizations

Keep the input structure by avoiding these transformations.

- Merging identical Rhythms
- Extracting common Groups from different Rhythms
- Removing duplicate layers
- Deleting apparently redundant Groups
- Flattening Rhythms
- Adding shared parents across Rhythms

A separate linter could suggest changes. The Compiler preserves the input's meaning.

---

# 7. ID model

## 7.1. Scene ID

Assign each Scene a unique Scene ID.

It identifies one object in the Score's `measures` sequence.

Identical objects still receive distinct IDs.

Replays of a Scene use the same Scene ID.

The implementation chooses the numeric assignment order.

## 7.2. Node ID

A Scene of length \(L\) uses these Node IDs.

| Node ID | Meaning |
|---|---|
| `0` | Shared Root |
| `1` through `L` | Shared Leaves |
| `L+1` onward | Intermediate rectangles for each Rhythm |

The Root ID is always 0.

Assign Leaf IDs from 1 through L in time order.

Assign unique intermediate IDs starting at L+1.

The implementation chooses the assignment order for intermediate rectangles.

Each Rhythm's intermediate rectangles receive independent IDs.

A rectangle keeps its ID when extended.

## 7.3. ID scope

Node IDs are scoped to a Scene.

Different Scenes may use the same Node ID values.

To identify a node across Scenes, use this pair.

```text
(SceneId, NodeId)
```

Intermediate IDs identify rectangles in a compiled Score during program execution.

A compiler version or traversal change can change the assignment order.

IDs must stay stable within a compilation result.

## 7.4. ID Assigner

Assign IDs in a small step logically separate from Score compilation.

The step may live inside the Score Compiler.

The ID Assigner has four jobs.

- Assign Scene IDs.
- Reserve the shared Root ID.
- Reserve shared Leaf IDs.
- Assign intermediate rectangle IDs.

The Compiler interprets meter, and the Layout Resolver calculates screen coordinates.

---

# 8. Score Compiler

## 8.1. Responsibilities

The Score Compiler validates the DSL and produces a logical representation ready for rendering.

**The output describes the rectangles for each Scene.**

It includes the decomposition into intermediate rectangles.

The Compiler has the following responsibilities.

1. Parse JSON or YAML.
2. Parse the Lisp-like DSL.
3. Expand integer shorthand.
4. Validate structure and meaning.
5. Resolve BPM and Unit inheritance.
6. Validate Repeat.
7. Build the shared Root and Leaves for each Scene.
8. Decompose each Rhythm into intermediate rectangles.
9. Calculate vertical extension for uneven trees.
10. Calculate logical coordinates.
11. Assign IDs through the ID Assigner.
12. Calculate Scene lengths and the full timeline.

Return an error for invalid input.

## 8.2. Logical rectangles

The Compiler uses logical coordinates.

Each rectangle contains the following data.

```rust
struct GridRect {
    id: NodeId,

    start_unit: usize,
    length_units: usize,

    layer: usize,
    layer_span: usize,
}
```

It may also contain any of these fields.

- Rhythm index
- The number to display
- The rectangle kind (Root, Intermediate, or Leaf)
- Other metadata needed for layout

The implementation chooses the Rust types.

### Coordinates

`start_unit` is the offset from the start of the Scene, measured in Units.

`length_units` is the number of Units the rectangle covers.

`layer` and `layer_span` are logical vertical coordinates.

All four values must be representable as integers.

They are independent of resolution, pixel coordinates, and FPS.

## 8.3. Compiler output invariants

Every compiled Scene must satisfy these conditions.

1. It has at least one Rhythm.
2. All Rhythms have the same total length.
3. It has exactly one Root.
4. It has exactly L Leaves.
5. Each Rhythm owns its intermediate rectangles.
6. Every rectangle has a valid ID.
7. Node IDs are unique within a Scene.
8. Every rectangle covers a valid Unit interval.
9. Every intermediate layer of each Rhythm covers the exact full Unit interval.
10. Each extended intermediate rectangle has one ID.
11. BPM and Unit inheritance is fully resolved.
12. Repeat is valid.
13. Its playback duration can be determined.

The Resolvers can rely on these invariants without parsing or validating the Score or DSL again.

---

# 9. Time model

## 9.1. Unit duration

Let \(b\) be the BPM and \(u\) the Unit.

BPM counts quarter notes, so

\[
T_{\text{unit}}=\frac{60}{b}\cdot4u
\]

Example

```text
bpm = 120
unit = 1/8
```

gives

```text
T_unit = 0.25 seconds
```

One playback of a Scene of length L lasts

\[
T_{\text{scene}}=L\cdot T_{\text{unit}}
\]

With R repeats, the duration is

\[
T_{\text{total scene}}=R\cdot T_{\text{scene}}
\]

Add the durations of all Scenes to find the Score duration.

## 9.2. Repeat

A Repeat plays a Scene definition several times.

Each playback uses the same Scene ID and Node IDs.

Determine the position within the current repetition and reuse the same logical rectangles.

Example

```text
Scene duration = 4 seconds
repeat = 3
```

plays the same Scene three times over 12 seconds.

Highlighting starts over at the first Unit of each repetition.

## 9.3. Time intervals

Time intervals are half-open.

```text
[start, end)
```

At the next Unit's exact start time, that Unit becomes active.

At the next Scene's exact start time, that Scene becomes active.

The last Scene's end time is the Score's end time.

Guard against accumulated rounding error at playback boundaries.

Use high-precision accumulation or rational arithmetic where possible.

Sample frames consistently with the video renderer's time representation.

---

# 10. Layout Resolver

## 10.1. Responsibilities

The Layout Resolver maps logical rectangles from the Compiler to screen coordinates.

Inputs

- Logical rectangles from a compiled Scene
- Screen dimensions
- Visual settings such as padding, spacing, and colors

Outputs

- Rectangles in pixel coordinates
- Label text and placement data as needed

The Layout Resolver uses the compiled rectangles without traversing the original AST.

The Compiler has already determined subdivisions and rectangle extensions.

## 10.2. Horizontal coordinates

Let L be the Scene length.

For an available width W, use this mapping.

\[
x=\frac{\text{start\_unit}}{L}W
\]

\[
w=\frac{\text{length\_units}}{L}W
\]

Here \(x\) is the left edge and \(w\) is the width.

All Rhythms share the Unit timeline, so their horizontal boundaries must align exactly.

Visual spacing and padding leave the logical time boundaries intact.

## 10.3. Vertical coordinates

Stack the layers in this order.

```text
Root
Rhythm 1 intermediate layers
Rhythm 2 intermediate layers
...
Rhythm N intermediate layers
Leaves
```

Rhythms may have different numbers of intermediate layers.

The Layout Resolver distributes rectangles over the available height using the Scene's total logical row count.

Use each intermediate rectangle's `layer_span` to determine its height.

Draw only the Groups represented in the compiled layout.

## 10.4. Visual style

Keep style separate from structure.

The rendering model includes these elements.

- Boundaries that distinguish rectangles
- Highlighting for active rectangles
- Stacked Root, intermediate divisions, and Leaves
- Numbers showing rectangle lengths
- An indicator for progress through the Score

Progress belongs to the Score indicator. Rectangles show their active state.

Font size, colors, spacing, and corner shapes are implementation details.

Shrink or omit labels when rectangles are too narrow for readable text.

Always draw the rectangles as defined by the layout.

---

# 11. Time Resolver

## 11.1. Responsibilities

The Time Resolver determines which Scene and Nodes are active at a given time in the Score.

Inputs

- Compiled Score
- Current time

Outputs

- Active Scene ID
- Current repetition index
- Current Unit index
- Set of active Node IDs
- Progress through the Score

Pixel coordinates and colors belong to the rendering path.

The Time Resolver runs independently of the Layout Resolver.

Both Resolvers use the Scene and Node IDs assigned by the Compiler.

## 11.2. Active Nodes

Let k be the active Unit index in the current Scene.

With zero-based indices, these Node IDs are active.

- Root: `0`
- Leaf: `k + 1`
- The ID of each intermediate rectangle containing Unit k

A logical rectangle R is active when

\[
R.start \le k < R.start+R.length
\]

A vertically extended rectangle has one Node ID and appears once in the active set.

## 11.3. Active Nodes across Rhythms

For each Rhythm, find the active Nodes among its intermediate rectangles.

All Rhythms use the same Unit index.

The following are active together.

- One shared Root
- One shared Leaf
- The active intermediate Nodes of Rhythm 1
- The active intermediate Nodes of Rhythm 2
- ...

This applies to every Rhythm in the Scene.

Include the active path of each Rhythm in the set of Node IDs.

## 11.4. Frame independence

The Time Resolver works independently of earlier frames.

It can resolve any time t in a single call.

Results must match when frames are

- rendered in chronological order
- rendered one at a time
- requested in reverse order
- rendered in parallel

Return an explicit result indicating that no Scene is active outside the Score's valid time interval.

---

# 12. Renderer

## 12.1. Responsibilities

The Renderer combines geometry from the Layout Resolver with active state from the Time Resolver to draw frames.

It uses the following data.

- The rectangle list
- Each rectangle's ID
- Each rectangle's position and size
- Each rectangle's label
- The set of active Node IDs
- Progress through the Score
- Style settings

Earlier stages handle the structure and timing details.

- Lisp grammar
- Group semantics
- Terminal Group
- Tree depth
- Rhythm subdivision
- BPM inheritance
- Repeat semantics

The Renderer consumes their resolved results.

## 12.2. Highlighting

Each rectangle is either active or inactive.

```text
Active
Inactive
```

Highlight active rectangles with a different color or brightness.

The highlight covers the entire rectangle.

The highlight stays uniform throughout playback.

For example, while the third Unit of a five-Unit rectangle plays, the entire rectangle is active.

The Score indicator provides continuous progress.

## 12.3. Score progress

Draw progress through the Score in a separate indicator.

The progress indicator is independent of the Rhythm tree.

Calculate progress from the current time and the Score duration.

Use one indicator for the entire Score.

## 12.4. Scene changes

When a Scene ends, use the next Scene's layout and active state.

Rhythm count, depth, and length may vary by Scene.

Lay out each Scene independently.

Each Scene keeps its own rectangles and Node IDs across the transition.

Transition animation is optional.

## 12.5. Video output

Use `fframes` for rendering.

Generate frames in Rust and encode silent video through FFmpeg.

Audio input, analysis, and mixing are outside the scope of SandVis.

Return an empty audio configuration where fframes requires one.

API references

- https://docs.rs/fframes/latest/fframes/
- https://docs.rs/fframes/latest/fframes/trait.Video.html

SandVis defines its own Scene semantics. Its Scenes need not map one-to-one to fframes `Scene` values.

Keep file I/O, DSL parsing, and structural calculations outside per-frame rendering.

Prepare as much data as possible before rendering begins.

---

# 13. Module boundaries and execution flow

The modules connect as follows.

```text
Input JSON or YAML
    |
    v
+-------------------------+
| Score Compiler          |
|                         |
| Score Parser            |
| Rhythm DSL Parser       |
| Semantic Validation     |
| Settings Inheritance    |
| Rect Decomposition      |
| Logical Coordinates     |
|                         |
|   +-----------------+   |
|   | ID Assigner     |   |
|   +-----------------+   |
+-------------------------+
    |
    v
Compiled Score
    |
    +-----------------------------+
    |                             |
    v                             v
+-----------------+       +-----------------+
| Layout Resolver |       | Time Resolver   |
|                 |       |                 |
| Logical -> Pixel|       | Time -> IDs     |
+-----------------+       +-----------------+
    |                             |
    +--------------+--------------+
                   |
                   v
             +-----------+
             | Renderer  |
             | (fframes) |
             +-----------+
                   |
                   v
             Silent Video
```

## 13.1. Score Compiler

Determines the musical structure.

Reads a JSON or YAML Score and its Rhythm DSL.

Produces validated logical Scenes and rectangles.

Runs independently of fframes, FPS, and pixel coordinates.

## 13.2. Layout Resolver

Maps logical coordinates to screen coordinates.

Runs independently of playback state.

## 13.3. Time Resolver

Maps the current time to an active Scene and a set of active Nodes.

Runs independently of layout.

## 13.4. Renderer

Combines geometry and active state.

Uses the musical structure supplied by the Compiler.

## 13.5. ID Assigner

Assigns IDs in a small step inside the Score Compiler.

Its responsibility is limited to ID assignment.

---

# 14. Rust library and CLI

## 14.1. Library

The library exposes the core functionality independently of the CLI.

It must expose these operations.

1. Parse and compile Score input.
2. Access compiled Score data.
3. Resolve a Scene's layout.
4. Resolve active state at a given time.
5. Render video.

Conceptual API

```rust
compile_score(...)
resolve_layout(...)
resolve_time(...)
render_video(...)
```

These function names and argument types illustrate the interface.

Use idiomatic Rust types and `Result`-based error handling.

Keep parsing and resolution independent of CLI-only types and process exit functions.

## 14.2. CLI

The CLI uses the library's compilation and rendering logic.

Example invocation

```bash
sandvis render input.json -o output.mp4
```

Required CLI behavior

- Accept a JSON or YAML input file.
- Accept a destination path for the video.
- Print compile errors.
- Return a nonzero exit status on render failure.
- Write silent video on success.

Render settings may cover resolution, FPS, and style.

The initial implementation may use Full HD resolution and fixed FPS presets.

The implementation chooses the flags and default FPS.

The library works without the CLI argument parser.

## 14.3. File structure

The implementation chooses the directory layout and number of module files.

Keep the responsibilities of each module clear.

Add abstractions, traits, and modules where they make those responsibilities clearer.

---

# 15. Errors and validation

## 15.1. Failure behavior

**Compile and validate the entire input before starting video generation.**

Reject the entire render if any Scene is invalid.

An invalid Score produces no partial render.

Return errors for invalid input as written.

## 15.2. Required validation

Reject all of the following.

- Invalid JSON or YAML
- Missing or empty `measures`
- A Scene with a missing or empty `rhythm` string
- Invalid DSL tokens
- Unmatched parentheses
- An empty Group
- A zero or negative length
- A semicolon inside a Group
- An empty Rhythm
- Rhythms in the same Scene with different total lengths
- Missing BPM in the first Scene
- Missing Unit in the first Scene
- Invalid BPM
- Invalid Unit
- Zero or negative Repeat
- Integer overflow
- An invalid or uncomputable duration
- Input that exceeds resource limits

## 15.3. Diagnostics

Include the following details when available.

- Scene index
- Rhythm index
- Position in the DSL
- Cause of the error
- Expected and actual values

Examples

```text
Scene 3: Rhythm length mismatch
  Rhythm 1: 10 units
  Rhythm 2: 12 units
```

For syntax errors, report a position in the original string when possible.

The Rust library returns structured error types.

The CLI prints human-readable diagnostics.

## 15.4. Resource limits

Large integers, deep trees, many Scenes, and high Repeat counts can exhaust memory or computation.

Check these values for overflow and resource limits.

- Scene length
- Node count
- Tree depth
- Rectangle count
- Total video duration
- Expected frame count

The implementation chooses the limits.

Return a clear error when input exceeds a limit.

---

# 16. Test requirements

## 16.1. Basic grammar

These inputs must be valid.

```lisp
1
2
(1)
(2)
(1 1)
((1))
(1 (1 1))
((1 1) 1)
```

Check each input's total length, Group structure, intermediate rectangles, and Leaf count.

## 16.2. Uneven depth

Test these inputs.

```lisp
((3 3) (2 (2 2)))
(1 ((1 1)))
((1 (1 1)) 1)
```

Check these properties.

- All shared Leaves align on the bottom layer.
- Intermediate rectangles extend through the correct layers.
- Extended rectangles retain their Node IDs.
- Each intermediate row covers the entire time interval.

## 16.3. Multiple Rhythms

```lisp
(1 (1 1));((1 1) 1)
((2 3) (2 3));(3 2 3 2)
((2 3) (2 3));((3 2) (3 2))
(2 2 2);(3 3)
1;1
```

Check these properties.

- There is one shared Root.
- There is one set of shared Leaves.
- Each Rhythm has its own intermediate rectangles.
- Intermediate rectangles have unique IDs.
- Identical subdivisions in different Rhythms remain separate.
- Rhythm order is preserved.

## 16.4. Invalid DSL

```lisp
()
(1 ())
(0 3)
(-1 3)
(2 3);(2 2)
(2 3);
;(2 3)
(2;3)
```

All these inputs must fail compilation.

## 16.5. Timing and inheritance

Verify the following behavior.

- Required properties in the first Scene
- BPM inheritance
- Unit inheritance
- Repeat counts reset in the next Scene
- Leaf duration when BPM changes
- Leaf duration when Unit changes
- Start and end of each repetition
- Active state at exact Scene boundaries
- Cumulative video duration
- Scene and Node ID reuse across repetitions

## 16.6. Node ID

Each Scene must satisfy these ID rules.

```text
Root ID = 0

Leaf IDs = 1..L

Intermediate IDs >= L+1
```

All IDs must be unique within the Scene.

Tests may assume only the assignment rules above.

## 16.7. Property-based Testing

Generate valid trees and check these properties.

1. Each internal Group's length equals the sum of its children's lengths.
2. Every intermediate row covers the full length L of its Rhythm.
3. Rectangles in the same row have disjoint time intervals.
4. At each Unit position, exactly one rectangle in each intermediate row of that Rhythm covers the Unit.
5. Extended rectangles keep their IDs.
6. The shared Root and Leaves have the expected counts and IDs.
7. Rhythms with the same total length share a timeline.
8. At every valid time, the active Unit and active rectangles agree.
9. For the same compilation result and time, the Resolver always returns the same result.
10. Repeating a Scene preserves its internal structure.

Add layout snapshots where practical.

---

# 17. Reference examples

## 17.1. One Rhythm

```lisp
((3 3 3 3) (2 3 3 3))
```

Total length

```text
23
```

Layer structure

```text
23
├─ 12
│  ├─ 3
│  ├─ 3
│  ├─ 3
│  └─ 3
└─ 11
   ├─ 2
   ├─ 3
   ├─ 3
   └─ 3
```

The final layout has these divisions.

```text
23

12 | 11

3 | 3 | 3 | 3 | 2 | 3 | 3 | 3

1 x 23
```

## 17.2. Two Rhythms with different depths

```lisp
((2 3) (2 3));(2 2 2 2 2)
```

Total length

```text
10
```

Visualization

```text
10

5 | 5
2 | 3 | 2 | 3

2 | 2 | 2 | 2 | 2

1 x 10
```

## 17.3. Duplicate upper layers

```lisp
((2 3) (2 3));((3 2) (3 2))
```

Visualization

```text
10

5 | 5
2 | 3 | 2 | 3

5 | 5
3 | 2 | 3 | 2

1 x 10
```

The two `5 | 5` layers are independent sets of rectangles.

## 17.4. Direct Unit and shared Leaf

```lisp
(1 (1 1));((1 1) 1)
```

Visualization

```text
3

1 | 2

2 | 1

1 | 1 | 1
```

The intermediate `1` and the `1` in the Leaf row have different Node IDs.

## 17.5. Complete Score

```json
{
  "title": "SandVis Demo",
  "measures": [
    {
      "rhythm": "((3 3 3 3) (2 3 3 3))",
      "bpm": 120,
      "unit": "1/8",
      "repeat": 2
    },
    {
      "rhythm": "((2 3) (2 3));((3 2) (3 2))",
      "bpm": 150
    },
    {
      "rhythm": "(1 (1 1));((1 1) 1)",
      "unit": "1/16"
    }
  ]
}
```

Calculated values

| Scene | Length | BPM | Unit | Repeat | Total Duration |
|---|---:|---:|---|---:|---:|
| 1 | 23 | 120 | 1/8 | 2 | 11.5 s |
| 2 | 10 | 150 | 1/8 | 1 | 2.0 s |
| 3 | 3 | 150 | 1/16 | 1 | 0.3 s |

Total duration

```text
13.8 seconds
```

The FPS and frame rounding policy determine the exact output frame count.

The video contains no audio track.

---

# 18. Out of scope

The following features are outside the current scope.

- Reading audio files
- Analyzing audio
- Detecting BPM
- Detecting time signatures
- Analyzing MIDI
- Visualizing pitch or melody
Combining audio with the video
- Playing music in real time
- A graphical editor
- Automatically optimizing the user's Rhythms
- Automatically expanding polymeters to their least common multiple
- Groups spanning Scene boundaries
- Separate Unit or BPM settings per Rhythm
- BPM or Unit changes within a Scene
- Independent Repeat counts for different Rhythms
- Exactly representing arbitrary irrational time ratios
- Showing partial progress inside a rectangle

Tools built on SandVis can provide these features as needed.

A graphical wrapper could add an audio file to the completed video, for example.

SandVis keeps the core library and CLI focused on silent output.

Keep the model limited to the features in scope.

---

# 19. Implementation order

Suggested implementation order

### Phase 1 — Score Compiler

- Parse JSON or YAML.
- Parse the DSL.
- Build the AST.
- Validate semantics.
- Resolve inheritance.
- Decompose Rhythms into rectangles.
- Handle vertical extension.
- Assign IDs.

At this stage, it should be possible to inspect logical rectangles without generating video.

### Phase 2 — Resolvers

- Layout Resolver
- Time Resolver
- Calculate Scene timelines.
- Support Repeat.
- Resolve active Nodes.

Each Resolver should be testable on its own.

### Phase 3 — Renderer

- Integrate fframes.
- Draw the rectangles.
- Highlight active Nodes.
- Show progress through the Score.
- Handle Scene changes.
- Write silent video.

### Phase 4. CLI and stabilization

- Handle CLI input and output.
- Write diagnostics.
- Expose render settings.
- Add regression tests.
- Property-based Testing
- Write documentation and examples.

File layout and commit structure are left to the implementation.

---

# 20. Completion criteria

The initial implementation must meet all these criteria.

1. It works as a Rust library.
2. The CLI offers the same core functionality.
3. It parses JSON, YAML, and the Lisp-like DSL correctly.
4. It resolves BPM and Unit inheritance and handles Repeat.
5. It checks that all Rhythms in a Scene have equal length.
6. Each Scene has a shared Root and shared Leaves.
7. It generates each Rhythm's intermediate rectangles independently.
8. It distinguishes a Direct Unit's intermediate rectangle from its shared Leaf.
9. It extends rectangles correctly in uneven trees.
10. It follows the Node ID rules.
11. The Layout and Time Resolvers operate independently.
12. It highlights all Nodes active at the current time.
13. It shows overall Score progress in a separate indicator.
14. It generates silent video.
15. It rejects invalid input before rendering.
16. It passes tests for the specified edge cases and invariants.

---

# 21. Implementation priorities

The goal is a small tool with predictable output.

**Build an independent Rust tool that turns explicit layers of musical time into video accurately.**

Prioritize these qualities.

- Structural accuracy
- Preservation of the user's meaning
- Simple module boundaries
- Deterministic timing
- Reusable Rust library and CLI
- Clear error handling
- A small feature set and only the abstractions it needs

Choose suitable data structures, file layout, ID assignment order, and rendering techniques where the specification leaves them open.

Preserve the defined invariants.

**Dumb on purpose.**
