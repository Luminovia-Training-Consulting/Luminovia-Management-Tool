// Supabase's main worker extends the stock Deno runtime with these APIs.
declare namespace Deno.errors {
    class InvalidWorkerCreation extends Error {}
    class WorkerRequestCancelled extends Error {}
    class WorkerRequestIdleTimeout extends Error {}
    class InvalidWorkerResponse extends Error {}
    class WorkerAlreadyRetired extends Error {}
}

declare const EdgeRuntime: {
    applySupabaseTag(source: Request, target: Request): void;
    miCollect(): void;
    userWorkers: {
        tryCleanupIdleWorkers(timeoutMs: number): Promise<number>;
        create(options: {
            servicePath: string;
            memoryLimitMb: number;
            workerTimeoutMs: number;
            context: {supervisor: {requestAbsentTimeoutMs: number}};
            noModuleCache: boolean;
            staticPatterns: string[];
            importMapPath: string;
            envVars: [string, string][];
        }): Promise<{fetch(request: Request): Promise<Response>}>;
    };
};
