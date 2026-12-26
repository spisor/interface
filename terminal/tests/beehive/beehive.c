#include "beehive/pages.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { LONGEST_NAME = 64 };

struct beehive_pages_handle {
    terminal_program program;
    const terminal_writer *writer;
    char prefix[LONGEST_NAME];
    int told;
    char fed[LONGEST_NAME];
};

static int is_page(const beehive_pages_handle *pages, const char *page, const char *name) {
    size_t length = strlen(pages->prefix);
    return strncmp(page, pages->prefix, length) == 0 && strcmp(page + length, name) == 0;
}

static weivel_status tell_hives(beehive_pages_handle *pages) {
    const terminal_writer *writer = pages->writer;
    const terminal_key keys[] = {{"f", "feed them"}};
    char told[LONGEST_NAME];
    terminal_row row = {0};
    snprintf(told, sizeof told, "The hives were told %d times.", ++pages->told);
    row.size = (uint32_t)sizeof row;
    row.id = "north";
    row.label = "North hive";
    row.keys = keys;
    row.key_count = sizeof keys / sizeof keys[0];
    writer->title(writer->context, "Hives", "");
    writer->text(writer->context, told, TERMINAL_ROLE_TEXT_MUTED);
    writer->row(writer->context, &row);
    writer->key(writer->context, "r", "look again");
    writer->status(writer->context, pages->fed, TERMINAL_ROLE_SUCCESS_TEXT);
    return WEIVEL_STATUS_OK;
}

static weivel_status tell_one_hive(beehive_pages_handle *pages) {
    const terminal_writer *writer = pages->writer;
    writer->title(writer->context, "North", "");
    writer->text(writer->context, "The bees are asleep.", TERMINAL_ROLE_TEXT);
    return WEIVEL_STATUS_OK;
}

static weivel_status tell(void *context, const char *page) {
    beehive_pages_handle *pages = context;
    return is_page(pages, page, "hives") ? tell_hives(pages) : tell_one_hive(pages);
}

static weivel_status chosen(void *context, const char *page, const char *row, const char *key) {
    beehive_pages_handle *pages = context;
    const terminal_writer *writer = pages->writer;
    char opened[2 * LONGEST_NAME];
    if (!is_page(pages, page, "hives")) {
        return WEIVEL_STATUS_OK;
    }
    if (strcmp(key, "r") == 0) {
        return writer->changed(writer->context);
    }
    if (strcmp(key, "f") == 0) {
        snprintf(pages->fed, sizeof pages->fed, "%s was fed.", row);
        return writer->changed(writer->context);
    }
    snprintf(opened, sizeof opened, "%s%s", pages->prefix, row);
    return writer->go(writer->context, opened);
}

static weivel_status filled(void *context, const char *page, const char *field, const char *value) {
    (void)context, (void)page, (void)field, (void)value;
    return WEIVEL_STATUS_OK;
}

static weivel_status left(void *context, const char *page) {
    (void)context, (void)page;
    return WEIVEL_STATUS_OK;
}

static weivel_status draw(void *context, const char *page, const char *area, uint32_t columns, uint32_t lines) {
    (void)context, (void)page, (void)area, (void)columns, (void)lines;
    return WEIVEL_STATUS_OK;
}

static weivel_status open(void *context, const beehive_open_argument *argument, beehive_pages_handle **pages,
                          const terminal_program **program, spisor_refusal *refusal) {
    beehive_pages_handle *made = calloc(1, sizeof *made);
    (void)context, (void)refusal;
    if (made == NULL) {
        return WEIVEL_STATUS_OUT_OF_MEMORY;
    }
    made->writer = argument->writer;
    snprintf(made->prefix, sizeof made->prefix, "%s", argument->prefix);
    made->program.size = (uint32_t)sizeof made->program;
    made->program.context = made;
    made->program.tell = tell;
    made->program.chosen = chosen;
    made->program.filled = filled;
    made->program.left = left;
    made->program.draw = draw;
    *pages = made;
    *program = &made->program;
    return WEIVEL_STATUS_OK;
}

static void close_pages(void *context, beehive_pages_handle *pages) {
    (void)context;
    free(pages);
}

static void release_refusal(void *context, spisor_refusal *refusal) {
    (void)context, (void)refusal;
}

const void *beehive_pages_table(void) {
    static const beehive_pages table = {sizeof table, NULL, open, close_pages, release_refusal};
    return &table;
}
