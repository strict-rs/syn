## Spans and error reporting

The token-based procedural macro API provides great control over where the
compiler's error messages are displayed in user code. Consider the error the
user sees if one of their field types does not implement `HeapSize`.

```rust
#[derive(HeapSize)]
struct Broken {
    ok: String,
    bad: std::thread::Thread,
}
```

By tracking span information all the way through the expansion of a procedural
macro as shown in the `heapsize` example, token-based macros in Syn are able to
trigger errors that directly pinpoint the source of the problem.

```console
error[E0277]: the trait bound `Thread: HeapSize` is not satisfied
 --> src/main.rs:9:5
  |
3 | #[derive(HeapSize)]
  |          -------- required by a bound introduced by this call
...
9 |     bad: std::thread::Thread,
  |     ^^^^^^^^^^^^^^^^^^^^^^^^ the trait `HeapSize` is not implemented for `Thread`
  |
  = help: the following other types implement trait `HeapSize`:
            &'a T
            Box<T>
            Demo<'a, T>
            String
            [T]
            u8
```

<br>
