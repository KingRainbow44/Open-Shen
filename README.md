<a id="readme-top"></a>

<div align="center">

[![Contributors][contributors-shield]][contributors-url]
[![Forks][forks-shield]][forks-url]
[![Stargazers][stars-shield]][stars-url]
[![Issues][issues-shield]][issues-url]
[![project_license][license-shield]][license-url]

</div>

<!-- PROJECT LOGO -->
<br />
<div align="center">
<a href="https://github.com/KingRainbow44/Open-Shen">
    <img src="docs/images/logo.png" alt="Logo" width="80" height="80">
  </a>
<h3 align="center">Open Shen</h3>

  <p align="center">
    A final attempt at reaching <i>Celestia</i>.
    <br />
    <a href="./docs/wiki/README.md"><strong>Explore the docs »</strong></a>
    <br />
    <br />
    <a href="https://github.com/KingRainbow44/Open-Shen/issues/new?labels=bug&template=bug.yml">Report Bug</a>
    &middot;
    <a href="https://discord.gg/sJ7VatCYvZ">Join Community</a>
    &middot;
    <a href="https://openshen.net">Website</a>
    &middot;
    <a href="https://openshen.net/downloads">Download</a>
  </p>
</div>

<!-- ABOUT THE PROJECT -->
## About The Project

*Open Shen* is the last attempt at making a complete and bulletproof server software implementation for *a certain anime game*.
It combines six years of knowledge and the last four years of work into a single cohesive codebase.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<!-- GETTING STARTED -->
## Getting Started

> [!NOTE]
> Most users will choose to **use the [installer](https://one.openshen.net)** instead of building from scratch.
> Please see our [website](https://openshen.net) for more information.

For **users looking to run Open Shen**, see [the quick start](docs/wiki/QUICK_START.md). Server
administrators want [the administrator quick start](docs/wiki/ADMIN_QUICK_START.md).

For *developers looking to run Open Shen*, see [setting up a development environment](docs/wiki/DEV_SETUP.md).

Below are high-level instructions for quick starts.

### Prerequisites

* For users, the [release binary](https://github.com/KingRainbow44/Open-Shen/releases), the [resource pack](https://github.com/Open-Shen/resources), and the 7.2 client
* For server administrators, Install [Docker Engine](https://docs.docker.com/engine/install) with Compose 2.23.1 or newer
* For developers, download/install/setup [Rust](https://rustup.rs) & the `nightly` channel
  * **NOTE:** Developers might find the development stack in `src/docker-compose.yml` to be more useful

### Installation

1. Clone the repo
   ```sh
   git clone https://github.com/KingRainbow44/Open-Shen.git
   ```
2. Build the workspace
   ```sh
   cargo build --workspace
   ```

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<!-- USAGE EXAMPLES -->
## Usage

See [the wiki](docs/wiki/README.md).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<!-- CONTRIBUTING -->
## Contributing

This project accepts all kinds of contributions, assuming you have **done the due diligence of verifying your code**. There is a difference between "code that works" and "code that *will* work". Understand what you are making before you jump into it.

Read the [contribution guide](CONTRIBUTING.md) before proposing changes.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

### Top contributors:

<a href="https://github.com/KingRainbow44/Open-Shen/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=KingRainbow44/Open-Shen" alt="contrib.rocks image" />
</a>

<!-- LICENSE -->
## License

Distributed under version 3 of the GNU Affero General Public License. See [LICENSE](LICENSE) for more information.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<!-- ACKNOWLEDGMENTS -->
## Acknowledgments

* [Melledy](https://github.com/Melledy) — Inspiring & pioneering a generation of reverse engineers
* [Armen Deroian](https://github.com/aderoian) — Providing the issue & pull request templates
* [Grasscutters Contributors](https://github.com/Grasscutters/Grasscutter/graphs/contributors) — Implementing features to create a complete game
* [The Crêperie](https://github.com/Crepe-Inc) — "because otherwise, this wouldn't have happened"
* [Joanne Tran](https://joannetran.artstation.com) — Artist of the background image used in branding
* The various people that lended their tokens to this project

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<!-- MARKDOWN LINKS & IMAGES -->
[contributors-shield]: https://img.shields.io/github/contributors/KingRainbow44/Open-Shen.svg?style=for-the-badge
[contributors-url]: https://github.com/KingRainbow44/Open-Shen/graphs/contributors
[forks-shield]: https://img.shields.io/github/forks/KingRainbow44/Open-Shen.svg?style=for-the-badge
[forks-url]: https://github.com/KingRainbow44/Open-Shen/network/members
[stars-shield]: https://img.shields.io/github/stars/KingRainbow44/Open-Shen.svg?style=for-the-badge
[stars-url]: https://github.com/KingRainbow44/Open-Shen/stargazers
[issues-shield]: https://img.shields.io/github/issues/KingRainbow44/Open-Shen.svg?style=for-the-badge
[issues-url]: https://github.com/KingRainbow44/Open-Shen/issues
[license-shield]: https://img.shields.io/github/license/KingRainbow44/Open-Shen.svg?style=for-the-badge
[license-url]: https://github.com/KingRainbow44/Open-Shen/blob/main/LICENSE
