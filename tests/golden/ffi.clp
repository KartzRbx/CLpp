<< Native functions from the C library, the same on Windows, Linux and macOS.
extern "c" i32 abs(i32 x)
extern "c" u64 strlen(string text)
extern "c" i32 atoi(string text)
extern "c" i32 toupper(i32 letter)
extern "m" float sqrt(float x)
extern "m" f64 pow(f64 x, f64 y)
extern "m" f64 floor(f64 x)

post(abs(-42))
post(strlen("hello"))
post(atoi("123") + 1)
post(toupper(97))
post(sqrt(2.25))
post(pow(2, 10))
post(floor(7.9))

<< i32 results come back with their sign; strings stay CL++ strings.
number shouted = toupper(122)
post(shouted)
string word = "native"
post(strlen(word) * 2)

<< An extern is an ordinary function value too.
auto absolute = abs
post(absolute(-7))
