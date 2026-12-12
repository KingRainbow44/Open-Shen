// Welcomes players on login and sends a gift with the `gift` command, answered from on_reply.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "plugin.h"

// Mora.
#define GIFT_ITEM 202
#define GIFT_COUNT 1000
#define PENDING_CAP 64
#define HTTP_NOT_FOUND 404
#define LINE_CAP 64

typedef open_shen_plugin_commands_command_output_t command_output_t;

// A gift waiting on its routed op: the ticket, the command call to answer and who gets it.
typedef struct {
    uint64_t ticket;
    uint64_t call;
    uint32_t to;
} pending_gift_t;

static pending_gift_t pending[PENDING_CAP];
static size_t pending_len;

static bool registers(void) {
    open_shen_plugin_host_plugin_context_t context;
    open_shen_plugin_host_context(&context);
    bool service = context.instance.tag == OPEN_SHEN_PLUGIN_TYPES_INSTANCE_KIND_SERVICE;
    open_shen_plugin_host_plugin_context_free(&context);

    return service;
}

// Owns its text, since the host frees a returned output after the call.
static command_output_t output(uint8_t status, const char *text) {
    open_shen_plugin_commands_styled_span_t *span = malloc(sizeof *span);
    plugin_string_dup(&span->text, text);
    span->style = OPEN_SHEN_PLUGIN_COMMANDS_TEXT_STYLE_PLAIN;
    open_shen_plugin_commands_styled_line_t *line = malloc(sizeof *line);
    line->spans = (open_shen_plugin_commands_list_styled_span_t){span, 1};

    return (command_output_t){status, {line, 1}};
}

bool exports_plugin_init(plugin_string_t *config, plugin_string_t *err) {
    plugin_string_free(config);
    if (!registers()) {
        return true;
    }

    open_shen_plugin_host_host_error_t error;
    open_shen_plugin_host_subscribe(
        OPEN_SHEN_PLUGIN_EVENTS_EVENT_KIND_PLAYER_LOGGED_IN, OPEN_SHEN_PLUGIN_EVENTS_MODE_SYNC, &error
    );

    plugin_string_t word;
    plugin_string_set(&word, "gift");
    open_shen_plugin_commands_arg_spec_t to = {.kind = OPEN_SHEN_PLUGIN_COMMANDS_ARG_KIND_PLAYER};
    plugin_string_set(&to.name, "to");
    open_shen_plugin_commands_command_spec_t spec = {
        .path = {&word, 1},
        .args = {&to, 1},
        .targets_player = true,
    };
    plugin_string_set(&spec.summary, "Sends another player a welcome gift");
    open_shen_plugin_commands_host_error_t command_error;
    open_shen_plugin_commands_register(&spec, &command_error);

    return true;
}

void exports_plugin_on_event(plugin_event_t *event) {
    if (event->tag == OPEN_SHEN_PLUGIN_EVENTS_EVENT_PLAYER_LOGGED_IN) {
        plugin_string_t text;
        plugin_string_set(&text, "Welcome back.");
        open_shen_plugin_game_host_error_t error;
        open_shen_plugin_game_send_system_message(event->val.player_logged_in.uid, &text, &error);
    }
    plugin_event_free(event);
}

void exports_plugin_on_check(plugin_check_t *check, plugin_verdict_t *ret) {
    plugin_check_free(check);
    ret->tag = OPEN_SHEN_PLUGIN_EVENTS_VERDICT_ALLOW;
}

void exports_plugin_on_packet(
    plugin_direction_t direction,
    plugin_packet_target_t *target,
    uint16_t kind,
    plugin_list_u8_t *body,
    plugin_packet_action_t *ret
) {
    plugin_packet_target_free(target);
    plugin_list_u8_free(body);
    ret->tag = OPEN_SHEN_PLUGIN_PACKETS_PACKET_ACTION_PASS;
}

void exports_plugin_on_message(plugin_message_t *message) {
    plugin_message_free(message);
}

bool exports_plugin_on_request(plugin_message_t *message, plugin_list_u8_t *ret, plugin_string_t *err) {
    plugin_message_free(message);
    plugin_string_dup(err, "no request handler");

    return false;
}

void exports_plugin_on_reply(uint64_t ticket, plugin_reply_t *reply) {
    for (size_t i = 0; i < pending_len; i++) {
        if (pending[i].ticket != ticket) {
            continue;
        }

        char line[LINE_CAP];
        command_output_t answer;
        if (reply->tag == OPEN_SHEN_PLUGIN_REPLIES_REPLY_OP && !reply->val.op.is_err) {
            snprintf(line, sizeof line, "Sent %u the gift.", pending[i].to);
            answer = output(OPEN_SHEN_PLUGIN_TYPES_COMMAND_STATUS_SUCCESS, line);
        } else {
            answer = output(OPEN_SHEN_PLUGIN_TYPES_COMMAND_STATUS_ERROR, "The gift could not be sent.");
        }
        open_shen_plugin_commands_host_error_t error;
        open_shen_plugin_commands_reply(pending[i].call, &answer, &error);
        open_shen_plugin_commands_command_output_free(&answer);
        pending[i] = pending[--pending_len];
        break;
    }
    plugin_reply_free(reply);
}

void exports_plugin_on_timer(uint64_t id, uint64_t tag) {}

static void answer_gift(plugin_command_call_t *call, plugin_command_reply_t *ret) {
    open_shen_plugin_commands_arg_value_t *to = NULL;
    for (size_t i = 0; i < call->args.len; i++) {
        if (call->args.ptr[i].value.tag == OPEN_SHEN_PLUGIN_COMMANDS_ARG_VALUE_PLAYER) {
            to = &call->args.ptr[i].value;
        }
    }
    ret->tag = OPEN_SHEN_PLUGIN_COMMANDS_COMMAND_REPLY_OUTPUT;
    if (to == NULL) {
        ret->val.output = output(OPEN_SHEN_PLUGIN_TYPES_COMMAND_STATUS_ERROR, "Name who gets the gift.");
        return;
    }
    if (pending_len == PENDING_CAP) {
        ret->val.output = output(OPEN_SHEN_PLUGIN_TYPES_COMMAND_STATUS_ERROR, "Too many gifts pending.");
        return;
    }

    open_shen_plugin_types_item_count_t gift = {GIFT_ITEM, GIFT_COUNT};
    open_shen_plugin_game_admin_op_t op = {.tag = OPEN_SHEN_PLUGIN_GAME_ADMIN_OP_GRANT_ITEMS};
    op.val.grant_items = (open_shen_plugin_game_list_item_count_t){&gift, 1};
    open_shen_plugin_game_op_outcome_t outcome;
    open_shen_plugin_game_op_error_t error;
    if (!open_shen_plugin_game_run_op(to->val.player, &op, &outcome, &error)) {
        open_shen_plugin_game_op_error_free(&error);
        ret->val.output = output(OPEN_SHEN_PLUGIN_TYPES_COMMAND_STATUS_ERROR, "The gift could not be sent.");
        return;
    }

    char line[LINE_CAP];
    snprintf(line, sizeof line, "Sent %u the gift.", to->val.player);
    if (outcome.tag == OPEN_SHEN_PLUGIN_GAME_OP_OUTCOME_DONE) {
        ret->val.output = output(OPEN_SHEN_PLUGIN_TYPES_COMMAND_STATUS_SUCCESS, line);
    } else {
        pending[pending_len++] = (pending_gift_t){outcome.val.pending, call->id, to->val.player};
        ret->tag = OPEN_SHEN_PLUGIN_COMMANDS_COMMAND_REPLY_PENDING;
    }
    open_shen_plugin_game_op_outcome_free(&outcome);
}

void exports_plugin_on_command(plugin_command_call_t *call, plugin_command_reply_t *ret) {
    answer_gift(call, ret);
    plugin_command_call_free(call);
}

bool exports_plugin_on_script_call(
    plugin_string_t *name,
    plugin_script_context_t *cx,
    plugin_lua_values_t *args,
    plugin_lua_values_t *ret,
    plugin_string_t *err
) {
    plugin_string_free(name);
    plugin_script_context_free(cx);
    plugin_lua_values_free(args);
    plugin_string_dup(err, "no script handler");

    return false;
}

void exports_plugin_on_http(plugin_http_request_t *request, plugin_http_reply_t *ret) {
    plugin_http_request_free(request);
    ret->tag = OPEN_SHEN_PLUGIN_HTTP_HTTP_REPLY_RESPONSE;
    ret->val.response = (open_shen_plugin_http_http_response_t){.status = HTTP_NOT_FOUND};
}

void exports_plugin_on_snapshot(plugin_list_u8_t *ret) {
    *ret = (plugin_list_u8_t){NULL, 0};
}

void exports_plugin_on_restore(plugin_list_u8_t *state) {
    plugin_list_u8_free(state);
}

void exports_plugin_on_unload(void) {}
