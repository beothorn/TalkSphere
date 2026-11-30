# JavaScript engine

`evaluate(source, result_bytes)` evaluates the source as one script with no host facilities (no files, network, clock
or console) and returns an `Evaluation`:

- `Result(text)`: the final value converted with the language's standard string conversion, at most `result_bytes`;
- `Error(diagnostic)`: a syntax or runtime error, including one during conversion, with a diagnostic of at most
  `MAXIMUM_DIAGNOSTIC_BYTES` cut at a character boundary;
- `TooLarge`: the result text exceeds `result_bytes`.

The engine has no time limit of its own; the launcher enforces it from outside. `truncate(text)` bounds a diagnostic.
