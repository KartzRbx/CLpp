<< Golden test: the type written on a number literal. `255u8` means
<< `(u8 255)`: the value must fit the type, and the variable or expression
<< gets that exact type.

u8 level = 255u8
post(level)
post(-128i8 .: " " .: 127i8)
post(65535u16 .: " " .: 4294967295u32)
post(0xFFu16 .: " " .: 0b1010u8)
post(1_000_000i64)
post(0.1f32)
post(0.3f16)
post(2.5f64)
post(7f32)

<< Arithmetic still wraps or rounds through the variable's type.
u8 small = 250u8
small += 10u8
post(small)

<< A suffixed literal is a typed value: it can go where that type is expected.
i16 Clamp(i16 value) {
    if (value > 100i16) {
        return 100i16
    }
    return value
}
post(Clamp(300i16) .: " " .: Clamp(-5i16))
