/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/http@0.1.0' {
  /**
   * Only from the service instance's `init`.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function route(prefix: string): void;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function respond(requestId: bigint, response: HttpResponse): void;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  export interface HttpRequest {
    /**
     * For `respond` after a `pending` answer.
     */
    id: bigint,
    method: string,
    /**
     * Below `/plugins/<id>`.
     */
    path: string,
    query: string,
    headers: Array<[string, string]>,
    body: Uint8Array,
    address: string,
  }
  export interface HttpResponse {
    status: number,
    headers: Array<[string, string]>,
    body: Uint8Array,
  }
  export type HttpReply = HttpReplyResponse | HttpReplyPending;
  export interface HttpReplyResponse {
    tag: 'response',
    val: HttpResponse,
  }
  /**
   * The answer follows through `respond`.
   */
  export interface HttpReplyPending {
    tag: 'pending',
  }
}
