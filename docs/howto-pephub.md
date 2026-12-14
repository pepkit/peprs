# How to use PEPHub and private projects

[PEPHub](https://pephub.databio.org) is a registry for PEPs. You can load any public project from it by name, and private projects after logging in.

## Registry paths

A project on PEPHub has a registry path: `namespace/name:tag`, for example `databio/example:default`.
The namespace is a user or an organization. If you leave out `:tag`, `peprs` uses the `default` tag.

## Load a public project

=== "Python"

    ```python
    import peprs

    project = peprs.Project("databio/example:default")
    print(len(project))  # 6
    ```

=== "Wasm"

    ```js
    import init, { WasmProject } from "@databio/peprs";

    await init();

    const response = await fetch(
      "https://pephub-api.databio.org/api/v1/projects/databio/example?tag=default"
    );
    const project = new WasmProject(await response.text());
    console.log(project.len()); // 6
    ```

=== "CLI"

    ```bash
    peprs client pull databio/example:default -p peps/
    ```

    ```text
    Project 'databio/example:default' successfully saved to peps/databio_example_default
    ```

    The folder contains `project_config.yaml` and the sample tables, ready for `peprs inspect`, `peprs validate`, or any other PEP tool.
    Add `--zip` to save a zip file instead: `peprs client pull databio/example:default -p example.zip --zip`.

## Log in

To load private projects, log in once with the CLI:

```bash
peprs client login
```

If you already have a token, pass it directly:

```bash
peprs client login --token <your-token>
```

To use another PEPHub server, add `--url https://pephub.example.org`. Later requests go to that server.

## Save token in different place

By default, token is saved in `~/.pephubclient/jwt.toml`.
To keep it somewhere else, set the `PH_HOME` environment variable to a folder before you log in, and keep it set when you load projects:

```bash
export PH_HOME=/path/to/folder
peprs client login
```

## Log out

```bash
peprs client logout
```

This removes the saved token.

## See also

- [How to load a project](/peprs/howto-load/)
- [How to use peprs in Snakemake](/peprs/howto-snakemake/#use-a-pep-from-pephub): run a workflow on a PEPHub project.
- [PEPHub](https://pephub.databio.org)
