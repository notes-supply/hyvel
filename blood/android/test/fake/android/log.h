// Android's log, for running the library on the computer: see test.sh.
#include <stdio.h>
#include <stdlib.h>
#define __android_log_assert(cond, tag, ...) (fprintf(stderr, tag ": " __VA_ARGS__), abort())
