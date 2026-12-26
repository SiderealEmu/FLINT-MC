//! What a new plugin's folder has for GitHub: it builds and tests the plugin after every push, and publishes it.

use super::Language;

/// Where the newest Flint is. (Plugins made for an older one run on it too.)
const FLINT: &str = "https://github.com/SiderealEmu/FLINT-MC/releases/download/dev-build/flint-linux-x86_64";

/// What a machine of GitHub's needs to build a plugin in this language that it may not have, or not new enough.
fn tools(language: Language) -> &'static str {
    match language {
        // (`rust-toolchain.toml` says it all.)
        Language::Rust => "",
        Language::Java | Language::Kotlin => {
            "      - uses: actions/setup-java@v5\n        with:\n          distribution: temurin\n          java-version: '21'\n"
        }
        Language::JavaScript | Language::TypeScript => "      - uses: actions/setup-node@v6\n        with:\n          node-version: 24\n",
        Language::Python => "      - uses: actions/setup-python@v6\n        with:\n          python-version: '3.13'\n",
        Language::Go => "      - uses: actions/setup-go@v6\n        with:\n          go-version: stable\n          cache: false\n",
        Language::CSharp => "      - uses: actions/setup-dotnet@v5\n        with:\n          dotnet-version: 10.0.x\n",
    }
}

/// The file, and what is in it.
pub fn workflow(language: Language, id: &str) -> (String, String) {
    let (build, made, _) = language.build(id);
    let file = format!("{id}.wasm");
    let mut lines: Vec<String> = build.lines().map(|l| l.trim().to_string()).collect();
    if made != file {
        lines.push(format!("cp {made} {file}"));
    }
    let build: String = lines.iter().map(|l| format!("          {l}\n")).collect();
    let tools = tools(language);
    let text = format!(
        r#"# GitHub builds the plugin and plays its tests whenever something is pushed. A version's tag publishes it:
#   git tag v0.1.0
#   git push origin v0.1.0
# puts {file} on the project's page, under Releases, and `/plugins get github:<you>/<project>` installs it from there.
name: Plugin
on:
  push:
    branches: ['**']
    tags: ['v*']
  pull_request:
  workflow_dispatch:

permissions:
  contents: read

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
{tools}      - name: Build
        run: |
{build}      - name: Get Flint
        run: |
          curl -fsSL --retry 5 -o flint {FLINT}
          chmod +x flint
      # The game's data, which Flint gets from Mojang the first time.
      - uses: actions/cache@v5
        with:
          path: ~/.cache/flint
          key: flint-${{{{ hashFiles('flint') }}}}
          restore-keys: flint-
      - name: Test
        run: ./flint --test-plugin
      - name: Compare the tag with the plugin's version
        if: github.ref_type == 'tag'
        run: |
          ./flint --check-plugins {file} | tee about.txt
          grep -qF " ${{GITHUB_REF_NAME#v}} (plugin API" about.txt || {{
            echo "::error::The tag is $GITHUB_REF_NAME, but the plugin says that it is another version"
            exit 1
          }}
      - uses: actions/upload-artifact@v4
        with:
          name: {id}
          path: {file}

  publish:
    if: github.ref_type == 'tag'
    needs: test
    runs-on: ubuntu-latest
    permissions:
      contents: write
    steps:
      - uses: actions/download-artifact@v4
        with:
          name: {id}
      # (`/plugins get` leaves out what is marked as a pre-release: v1.0.0-beta.1 and the like.)
      - name: Publish
        run: gh release create "$GITHUB_REF_NAME" {file} --generate-notes $([[ $GITHUB_REF_NAME == *-* ]] && echo --prerelease)
        env:
          GH_TOKEN: ${{{{ github.token }}}}
          GH_REPO: ${{{{ github.repository }}}}
"#
    );
    (".github/workflows/plugin.yml".into(), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_builds_as_the_author_does() {
        let of = |language| workflow(language, "ruby-shop").1;
        assert!(of(Language::Rust).contains(
            "@v6\n      - name: Build\n        run: |\n          cargo build --release\n          \
             cp target/wasm32-wasip2/release/ruby_shop.wasm ruby-shop.wasm\n      - name: Get Flint\n"
        ));
        assert!(of(Language::TypeScript).contains("          npm install\n          npm run build\n      - name"));
        assert!(of(Language::Python).contains("          . .venv/bin/activate\n"));
        for language in [Language::Rust, Language::Kotlin, Language::JavaScript, Language::Go, Language::CSharp] {
            let text = of(language);
            assert!(!text.contains('\t') && !text.contains("{{{") && text.contains("key: flint-${{ hashFiles('flint') }}\n"), "{text}");
            assert!(
                text.contains("grep -qF \" ${GITHUB_REF_NAME#v} (plugin API\" about.txt || {\n")
                    && text.contains("create \"$GITHUB_REF_NAME\" ruby-shop.wasm ")
            );
        }
    }
}
