/*
 * Print what the library knows about a Bose product's features,
 * without connecting to it.
 *
 * Build (after `cargo build --release -p audiovek`):
 *
 *   cc -std=c99 -Wall -Wextra -Werror -I crates/audiovek \
 *      crates/audiovek/examples/feature_support.c \
 *      -L target/release -laudiovek -o feature_support
 *   LD_LIBRARY_PATH=target/release ./feature_support 0x4066
 */
#include <stdio.h>
#include <stdlib.h>

#include "audiovek.h"

static const char *const FEATURES[] = {
    "noise cancelling",   "stepped noise cancelling", "noise-cancelling settings",
    "self voice",         "audio modes",              "custom audio modes",
    "equalizer",          "battery prompt",           "immersive audio",
    "auto play/pause",    "auto answer",              "shortcut",
    "pairing toggle",     "party mode",               "pause key",
};

static const char *state(int support) {
    switch (support) {
    case AUDIOVEK_SUPPORT_SUPPORTED:
        return "supported";
    case AUDIOVEK_SUPPORT_UNSUPPORTED:
        return "unsupported";
    case AUDIOVEK_SUPPORT_UNKNOWN:
        return "unknown";
    default:
        return "invalid feature";
    }
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: %s <product id, e.g. 0x4066>\n", argv[0]);
        return 2;
    }
    unsigned long id = strtoul(argv[1], NULL, 0);
    if (id > 0xffff) {
        fprintf(stderr, "product id out of range: %s\n", argv[1]);
        return 2;
    }
    int n = (int)(sizeof FEATURES / sizeof FEATURES[0]);
    for (int f = 0; f < n; f++) {
        printf("%-26s %s\n", FEATURES[f], state(audiovek_feature_support((uint16_t)id, f)));
    }
    /* One past the last feature this example knows. */
    return audiovek_feature_support((uint16_t)id, n) == AUDIOVEK_SUPPORT_INVALID_FEATURE
               ? 0
               : 1;
}
