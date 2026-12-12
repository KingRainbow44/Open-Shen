variable "OWNER" {
    default = "kingrainbow44"
}

variable "TAGS" {
    default = "dev"
}

# docker/metadata-action fills this with the labels; empty for a local bake.
target "docker-metadata-action" {}

target "default" {
    name = server
    matrix = {
        server = ["sdk", "dispatch", "node", "dbgate", "game", "gate", "multi", "admin", "cli", "bin"]
    }
    inherits = ["docker-metadata-action"]
    context = "."
    dockerfile = "resources/Dockerfile"
    target = server
    platforms = ["linux/amd64"]
    # ghcr refuses upper case, and the GitHub owner name has some.
    tags = [for tag in split(",", TAGS) : "ghcr.io/${lower(OWNER)}/open-shen/${server}:${tag}"]
    cache-from = ["type=gha"]
    # bin holds every stage the others share, so one export covers them without racing.
    cache-to = server == "bin" ? ["type=gha,mode=max"] : []
}
