// Whether this chip multiplies many small numbers at once. It hears several times as fast then: `pick.cpp` chooses the kernels
// by it, and the settings app the models it offers.
#pragma once
#include <stdbool.h>
#ifdef __aarch64__
#include <asm/hwcap.h>
#include <sys/auxv.h>
static bool dot(void) {
    const unsigned long all = HWCAP_ASIMDDP | HWCAP_FPHP | HWCAP_ASIMDHP;
    return (getauxval(AT_HWCAP) & all) == all;
}
#else
static bool dot(void) { return false; }
#endif
