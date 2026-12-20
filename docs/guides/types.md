# What can move

| Python | TypeScript | Rattle parameter | Rattle result |
| --- | --- | --- | --- |
| `int` | none | `i64` | `i64` |
| `float` | `number` | `f64` | `f64` |
| `bool` | `boolean` | `bool` | `bool` |
| `str` | `string` | `&str` | `String` |
| `list[T]` | `T[]` | `Vec<T>` | `Vec<T>`, of scalars only |
| `None` | `void` | none | `()` |

A function stays when a type is missing or is another one, when it is async or a generator, or when it reads the
clock, files, the environment or something random. `analyze_project` gives the reason for each.

- `prove`: integers and booleans, without a loop. The kind that has been proved so far.
- `replay`: its types can cross, so a port can be compared with the original.
- `stay`: it cannot move, and the reason says why.

An answer that the port's types cannot hold, such as a Python integer of more than 64 bits, is counted as skipped.
The port makes no claim about it.
