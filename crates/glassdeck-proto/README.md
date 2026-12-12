# glassdeck-proto

The messages Glassdeck's programs send each other. The Link connects glassdeckd on your PC to the keyboard over USB, or over TCP for the Windows preview and stand-in boards. The compositor socket connects the receiver and glassdeck-gpu on the keyboard.

glassdeckd drops the connection to a keyboard whose programs encode messages differently from it. So when you change how a message is encoded, `the_wire_fingerprint_is_recorded` fails and prints the new `WIRE` value to put in. A new kind of message also needs a sample in that test.

## Testing

```sh
cargo test -p glassdeck-proto
```

The USB tests run against a simulated cable in memory, so they need no keyboard.
