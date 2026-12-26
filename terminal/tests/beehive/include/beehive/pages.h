#ifndef BEEHIVE_PAGES_H
#define BEEHIVE_PAGES_H

/**
 * @file
 * An invented library that makes pages for whichever program shows them, handed nothing of the terminal but its writer.
 */

#include <stddef.h>
#include <stdint.h>

#include "terminal/pages.h"

typedef struct beehive_pages_handle beehive_pages_handle;

/** First shape ends at `prefix`. */
typedef struct beehive_open_argument {
    uint32_t size;
    const terminal_writer *writer;
    const char *prefix;
} beehive_open_argument;

/** @revision 1 First shape ends at `release_refusal`. */
typedef struct beehive_pages {
    uint32_t size;
    void *context;
    weivel_status (*open)(void *context, const beehive_open_argument *argument, beehive_pages_handle **pages,
                          const terminal_program **program, spisor_refusal *refusal);
    void (*close)(void *context, beehive_pages_handle *pages);
    void (*release_refusal)(void *context, spisor_refusal *refusal);
} beehive_pages;

const void *beehive_pages_table(void);

#endif
