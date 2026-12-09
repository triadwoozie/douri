/* A small LV2 gain effect with an integer default, a latency port, and atom I/O. */
#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

typedef struct {
    const char *uri;
    void *data;
} Feature;

typedef struct {
    void *handle;
    uint32_t (*map)(void *, const char *);
} Map;

typedef struct Descriptor Descriptor;
struct Descriptor {
    const char *uri;
    void *(*instantiate)(const Descriptor *, double, const char *, const Feature *const *);
    void (*connect_port)(void *, uint32_t, void *);
    void (*activate)(void *);
    void (*run)(void *, uint32_t);
    void (*deactivate)(void *);
    void (*cleanup)(void *);
    const void *(*extension_data)(const char *);
};

typedef struct {
    void *ports[8];
    uint32_t seq;
    uint32_t chunk;
} Gain;

static void *instantiate(const Descriptor *desc, double rate, const char *path,
                         const Feature *const *features) {
    (void)desc;
    (void)rate;
    (void)path;
    for (; *features; features++) {
        if (strcmp((*features)->uri, "http://lv2plug.in/ns/ext/urid#map") == 0) {
            const Map *map = (*features)->data;
            Gain *gain = calloc(1, sizeof(Gain));
            if (gain) {
                gain->seq = map->map(map->handle, "http://lv2plug.in/ns/ext/atom#Sequence");
                gain->chunk = map->map(map->handle, "http://lv2plug.in/ns/ext/atom#Chunk");
            }
            return gain;
        }
    }
    return NULL;
}

static void connect_port(void *handle, uint32_t port, void *data) {
    ((Gain *)handle)->ports[port] = data;
}

static void run(void *handle, uint32_t count) {
    Gain *g = handle;
    const float *left = g->ports[0];
    const float *right = g->ports[1];
    float *out_l = g->ports[2];
    float *out_r = g->ports[3];
    const float gain = *(float *)g->ports[4];
    *(float *)g->ports[5] = 3.0f;
    const uint32_t *in_event = g->ports[6];
    uint32_t *out_event = g->ports[7];
    if (out_event[0] < 32 || out_event[1] != g->chunk ||
        in_event[0] != 8 || in_event[1] != g->seq) {
        _Exit(26);
    }
    out_event[0] = 8;
    out_event[1] = g->seq;
    if (count && left[0] == 1234.0f) {
        const struct timespec delay = {0, 250000000};
        nanosleep(&delay, NULL);
        _Exit(37);
    }
    for (uint32_t i = 0; i < count; i++) {
        out_l[i] = left[i] * gain;
        out_r[i] = right[i] * gain;
    }
}

static const Descriptor descriptor = {
    "urn:douri:test:lv2-gain", instantiate, connect_port, NULL, run, NULL, free, NULL,
};

const Descriptor *lv2_descriptor(uint32_t index) {
    return index == 0 ? &descriptor : NULL;
}
