#ifndef SONATRY_DATA_H
#define SONATRY_DATA_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

uint32_t sonatry_data_abi_version(void);
/* UTF-8 request/response. Free every returned JSON response with _free. */
char *sonatry_data_call(const char *request_json);
void sonatry_data_free(char *response_json);
/* PCM16 little-endian, interleaved. Binary buffers remain caller-owned. */
char *sonatry_data_audio_append(const char *request_json, const uint8_t *pcm, size_t byte_length);
char *sonatry_data_audio_read(const char *request_json, uint8_t *output, size_t capacity);

#ifdef __cplusplus
}
#endif
#endif
