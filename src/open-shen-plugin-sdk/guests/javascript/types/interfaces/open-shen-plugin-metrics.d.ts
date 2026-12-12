declare module 'open-shen:plugin/metrics@0.1.0' {
  export function counterAdd(name: string, value: bigint): void;
  export function gaugeSet(name: string, value: number): void;
  export function histogramRecord(name: string, value: number): void;
}
