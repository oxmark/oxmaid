# Changelog

## [0.9.0](https://github.com/oxmark/oxmaid/compare/v0.8.0...v0.9.0) (2026-12-29)


### Features

* draw diagrams as text with the Mermaid 13 renderer ([#121](https://github.com/oxmark/oxmaid/issues/121)) ([2e440d3](https://github.com/oxmark/oxmaid/commit/2e440d3849c61be3bb235975093a603c81b9f873))
* draw formulas in labels like Mermaid 13 ([#125](https://github.com/oxmark/oxmaid/issues/125)) ([2e6ff4a](https://github.com/oxmark/oxmaid/commit/2e6ff4ad174cd584b7496f8ca1cc606f0ff578cb))
* draw ZenUML diagrams as text ([#124](https://github.com/oxmark/oxmaid/issues/124)) ([0de3ac3](https://github.com/oxmark/oxmaid/commit/0de3ac37239f4a074196d285f8afe8a564a84994))
* port the Mermaid 13 ZenUML renderer ([#123](https://github.com/oxmark/oxmaid/issues/123)) ([a3e270c](https://github.com/oxmark/oxmaid/commit/a3e270c1b9f802c414b83bf31520b788a5b3f673))
* support c4-beta diagrams in the Mermaid 13 renderer ([#120](https://github.com/oxmark/oxmaid/issues/120)) ([7a67e71](https://github.com/oxmark/oxmaid/commit/7a67e719f4fd01287d82a30e3fbc60f9b8c6aa48))
* support embedded diagrams in the Mermaid 13 renderer ([#122](https://github.com/oxmark/oxmaid/issues/122)) ([1ab1fa0](https://github.com/oxmark/oxmaid/commit/1ab1fa02bddc8b52533f2bfe77fcab989ee715cb))
* support theme auto in the Mermaid 13 renderer ([#117](https://github.com/oxmark/oxmaid/issues/117)) ([28f2990](https://github.com/oxmark/oxmaid/commit/28f2990d5c0d3558803e93f5a857a1c1bcfaabbf))
* support YAML diagrams in the Mermaid 13 renderer ([#119](https://github.com/oxmark/oxmaid/issues/119)) ([3c40f31](https://github.com/oxmark/oxmaid/commit/3c40f310c47ff28bdc99b4ff76f1ef470b65332d))


### Bug Fixes

* read the attribute quotes of HTML tags in labels like Mermaid 13 ([#126](https://github.com/oxmark/oxmaid/issues/126)) ([2654f84](https://github.com/oxmark/oxmaid/commit/2654f846000e9f9dc1edd1fcdde84575bf2d5251))

## [0.8.0](https://github.com/oxmark/oxmaid/compare/v0.7.1...v0.8.0) (2026-12-29)


### ⚠ BREAKING CHANGES

* `render` and `RenderOptions::default()` render like Mermaid 13; use `RenderOptions::mermaid12()` for the previous output. The `mermaid13` Cargo feature is gone, and the Mermaid 12 renderer and `parse` need the `mermaid12` feature, on by default.

### Features

* render like Mermaid 13 by default ([#115](https://github.com/oxmark/oxmaid/issues/115)) ([9bcfe28](https://github.com/oxmark/oxmaid/commit/9bcfe282f7dc103c3ec3db285f97f7677ceff2f4))

## [0.7.1](https://github.com/oxmark/oxmaid/compare/v0.7.0...v0.7.1) (2026-12-25)


### Bug Fixes

* harden rendering against hostile diagrams ([#112](https://github.com/oxmark/oxmaid/issues/112)) ([793c5e8](https://github.com/oxmark/oxmaid/commit/793c5e8cf6e40e6f405677601151089a54f8d204))

## [0.7.0](https://github.com/oxmark/oxmaid/compare/v0.6.2...v0.7.0) (2026-12-22)


### Features

* add a Mermaid 13 render target and its conformance oracle ([#103](https://github.com/oxmark/oxmaid/issues/103)) ([1e36d2a](https://github.com/oxmark/oxmaid/commit/1e36d2a55f5cb7767287f239399f638eabe59e5c))
* put the Mermaid 13 renderer behind a default Cargo feature ([#110](https://github.com/oxmark/oxmaid/issues/110)) ([55c9cd7](https://github.com/oxmark/oxmaid/commit/55c9cd76ed8b3248fc1e4769aba1a7a531a890d0))
* **v13:** port flowchart, class, state, ER and the other graph diagrams ([#106](https://github.com/oxmark/oxmaid/issues/106)) ([cf357b6](https://github.com/oxmark/oxmaid/commit/cf357b68240224572cd366fcfbb3041e1863b24a))
* **v13:** port the ELK, tidy-tree, grid and swimlane layouts, agentflow and JSON ([#107](https://github.com/oxmark/oxmaid/issues/107)) ([974bcc4](https://github.com/oxmark/oxmaid/commit/974bcc4fc83664490976943e5c7e152d67e25cca))
* **v13:** port the graph kit and 17 more Mermaid 13 diagram types ([#105](https://github.com/oxmark/oxmaid/issues/105)) ([eb72a6f](https://github.com/oxmark/oxmaid/commit/eb72a6f7201bc9fcff74bc1f4dfaf886068a8026))
* **v13:** port the Mermaid 13 core, layout engines, info and pie ([#104](https://github.com/oxmark/oxmaid/issues/104)) ([ceb6ba6](https://github.com/oxmark/oxmaid/commit/ceb6ba6f79d184dde7cea47c64b132abc2a59604))


### Performance Improvements

* **styles:** reuse compiled stylesheets when they name the diagram id ([#101](https://github.com/oxmark/oxmaid/issues/101)) ([14783ca](https://github.com/oxmark/oxmaid/commit/14783ca52e38f71ab72326c79e3aedd3378b4b42))
* **v13:** speed up the Mermaid 13 renderer ([#108](https://github.com/oxmark/oxmaid/issues/108)) ([3344904](https://github.com/oxmark/oxmaid/commit/33449046bc0a7e3dc5f50ece67a72a28273c4c15))

## [0.6.2](https://github.com/oxmark/oxmaid/compare/v0.6.1...v0.6.2) (2026-12-16)


### Bug Fixes

* **swimlane:** accept 500 links like Mermaid ([#99](https://github.com/oxmark/oxmaid/issues/99)) ([977d390](https://github.com/oxmark/oxmaid/commit/977d3904d2bb01dd8a5cbf5c4a3e53ae521673d0))

## [0.6.1](https://github.com/oxmark/oxmaid/compare/v0.6.0...v0.6.1) (2026-12-15)


### Bug Fixes

* harden rendering against hostile input ([#97](https://github.com/oxmark/oxmaid/issues/97)) ([0cfb90e](https://github.com/oxmark/oxmaid/commit/0cfb90e34265ae5c68c18d0cbd797db4409009bb))

## [0.6.0](https://github.com/oxmark/oxmaid/compare/v0.5.0...v0.6.0) (2026-12-14)


### Features

* draw the hand-drawn look for state, mind map and agentflow diagrams ([#93](https://github.com/oxmark/oxmaid/issues/93)) ([51ce6c3](https://github.com/oxmark/oxmaid/commit/51ce6c35a60831e2a3b5d10c17a5efaa2904a5b8))


### Bug Fixes

* **class:** draw hand-drawn class and requirement diagrams like Mermaid 12.4.1 ([#89](https://github.com/oxmark/oxmaid/issues/89)) ([89c5616](https://github.com/oxmark/oxmaid/commit/89c56166c80639a929de0d86baeea1afd3754490))
* close the venn, sequence and other small gaps with Mermaid 12.4.1 ([#91](https://github.com/oxmark/oxmaid/issues/91)) ([860e576](https://github.com/oxmark/oxmaid/commit/860e576b6c64c76ee62da43f703064d6d89d9285))
* **er:** draw the hand-drawn look like Mermaid 12.4.1 ([#90](https://github.com/oxmark/oxmaid/issues/90)) ([fb74b2b](https://github.com/oxmark/oxmaid/commit/fb74b2be4d2704be253871541626415e9b557aab))
* **flowchart:** close the raw flowchart gaps with Mermaid 12.4.1 ([#87](https://github.com/oxmark/oxmaid/issues/87)) ([2ac7089](https://github.com/oxmark/oxmaid/commit/2ac7089735ae9f702e9a9413e16237073bdc2eeb))
* **flowchart:** match Mermaid 12.4.1's hand-drawn look ([#86](https://github.com/oxmark/oxmaid/issues/86)) ([f401f51](https://github.com/oxmark/oxmaid/commit/f401f51f8bb5833f2cfe24dbc9d2f8c51b7ebb74))
* read SVG lengths like Blink and close the last layout gaps ([#94](https://github.com/oxmark/oxmaid/issues/94)) ([3b1dc36](https://github.com/oxmark/oxmaid/commit/3b1dc36b0ac353a517e74821d84201698bb1c504))
* **swimlane:** port Mermaid 12.4's lane routing and hand-drawn look ([#88](https://github.com/oxmark/oxmaid/issues/88)) ([fe9f99a](https://github.com/oxmark/oxmaid/commit/fe9f99a026447dff52f0182e668e5e74d535b045))
* **text:** measure glyphs, fallbacks and line fits like Chromium ([#92](https://github.com/oxmark/oxmaid/issues/92)) ([3a6ab4a](https://github.com/oxmark/oxmaid/commit/3a6ab4ac797f8647ec0c620f54a6bf2e3dd4ba0f))

## [0.5.0](https://github.com/oxmark/oxmaid/compare/v0.4.0...v0.5.0) (2026-12-12)


### Features

* align conformance with Mermaid 12.4.1 ([#76](https://github.com/oxmark/oxmaid/issues/76)) ([02ca9f4](https://github.com/oxmark/oxmaid/commit/02ca9f457f6b184ac782bc5811502c003cc04e0e))
* **grid:** port Mermaid 12.4's grid layout ([#81](https://github.com/oxmark/oxmaid/issues/81)) ([7e28df0](https://github.com/oxmark/oxmaid/commit/7e28df0cabeaef619287e537aad0a02c04fef0fb))
* **layered:** port Mermaid 12.4's layered layout ([#80](https://github.com/oxmark/oxmaid/issues/80)) ([d2a3a75](https://github.com/oxmark/oxmaid/commit/d2a3a756cd417f6cd6a6df5930ad7a06def54759))


### Bug Fixes

* **gantt:** do not panic on wasm32-unknown-unknown, which has no clock ([#79](https://github.com/oxmark/oxmaid/issues/79)) ([8ab8d49](https://github.com/oxmark/oxmaid/commit/8ab8d494129c1eaee65cdd98e7e4ae6f75f27a8a))


### Performance Improvements

* **flowchart:** spell rough.js outlines faster ([#85](https://github.com/oxmark/oxmaid/issues/85)) ([2c4f361](https://github.com/oxmark/oxmaid/commit/2c4f361324db96f3b5a2ea062cd76f7187b30566))

## [0.4.0](https://github.com/oxmark/oxmaid/compare/v0.3.0...v0.4.0) (2026-12-09)


### Features

* **class:** lay out layout: dagre class diagrams with the dagre port ([#69](https://github.com/oxmark/oxmaid/issues/69)) ([1c6df26](https://github.com/oxmark/oxmaid/commit/1c6df26f169c1f63d6c590d7625980309e14cc10))
* draw flowchart and er labels as SVG text when htmlLabels is false ([#71](https://github.com/oxmark/oxmaid/issues/71)) ([601f608](https://github.com/oxmark/oxmaid/commit/601f6087a6f16989253069af7afe5ff2290cb56a))
* **er:** draw entity boxes with the rough.js port when a seed is set ([#63](https://github.com/oxmark/oxmaid/issues/63)) ([bc5aa43](https://github.com/oxmark/oxmaid/commit/bc5aa431d37c6d93d1de4a1c7aa559d120fcd971))
* **flowchart:** draw the hand-drawn look with rough.js ([#72](https://github.com/oxmark/oxmaid/issues/72)) ([7ba9553](https://github.com/oxmark/oxmaid/commit/7ba9553b6059395b7815ed823c6322af6aac4f43))
* **flowchart:** lay out layout: dagre charts with a dagre port ([#67](https://github.com/oxmark/oxmaid/issues/67)) ([0d6d5da](https://github.com/oxmark/oxmaid/commit/0d6d5da223e32799372762dd294c595b5a1bf195))


### Bug Fixes

* **class:** give a namespace named like its class its own layout id ([#75](https://github.com/oxmark/oxmaid/issues/75)) ([0cfb667](https://github.com/oxmark/oxmaid/commit/0cfb66727d166e653bacda75799a705a72a62a5f)), closes [#68](https://github.com/oxmark/oxmaid/issues/68)
* **class:** size hand-drawn class boxes by their rough.js outline ([#64](https://github.com/oxmark/oxmaid/issues/64)) ([5f2f544](https://github.com/oxmark/oxmaid/commit/5f2f544474d6e2c6e70cd8471b34565b506b5a85))
* **er:** size attribute labels with Mermaid's calculateTextWidth ([#62](https://github.com/oxmark/oxmaid/issues/62)) ([730e748](https://github.com/oxmark/oxmaid/commit/730e7482cf01d24f4ebe17c59f056b1aaff7189e))
* **flowchart:** accept a link on a continuation line and keep quotes raw in labels ([#60](https://github.com/oxmark/oxmaid/issues/60)) ([9baa898](https://github.com/oxmark/oxmaid/commit/9baa898d93ac1f33068e782b8b4f10fcb576bae4))
* **requirement:** size hand-drawn boxes by their rough.js outline ([#65](https://github.com/oxmark/oxmaid/issues/65)) ([b5c348b](https://github.com/oxmark/oxmaid/commit/b5c348b4e86dce77096e1f489ecf33525b1c41ce))
* **state:** write multi-line markdown labels as one paragraph with line breaks ([#61](https://github.com/oxmark/oxmaid/issues/61)) ([574897c](https://github.com/oxmark/oxmaid/commit/574897cfc4340e24453e46e7494098aa6bfe85b1))
* **text:** measure labels like Chromium (theme fonts, icons, wrapping, fallback glyphs) ([#70](https://github.com/oxmark/oxmaid/issues/70)) ([ff35efa](https://github.com/oxmark/oxmaid/commit/ff35efab14267d69561e89d5900f997e3b821686))


### Performance Improvements

* skip exact number expansions and cache themes and stylesheets ([#73](https://github.com/oxmark/oxmaid/issues/73)) ([075ab00](https://github.com/oxmark/oxmaid/commit/075ab0059636edd96fbad42ce6bffbc38fbc5dff))

## [0.3.0](https://github.com/oxmark/oxmaid/compare/v0.2.0...v0.3.0) (2026-12-04)


### Features

* enforce Mermaid's maxTextSize and maxEdges limits ([#45](https://github.com/oxmark/oxmaid/issues/45)) ([3c7f96e](https://github.com/oxmark/oxmaid/commit/3c7f96eebddbb7f3c44e822f6cf725ac89f321dc))
* port rough.js and draw class and requirement outlines with it ([#51](https://github.com/oxmark/oxmaid/issues/51)) ([97f8b6f](https://github.com/oxmark/oxmaid/commit/97f8b6f7faa9be8c4dddd9816f328729ba0b57da))


### Bug Fixes

* escape configured CSS inside flowchart and agentflow styles ([#46](https://github.com/oxmark/oxmaid/issues/46)) ([c25ac35](https://github.com/oxmark/oxmaid/commit/c25ac355e0c24e6e2fa1351712fc1839e1c13c19))


### Performance Improvements

* **elk:** speed up model order sorting and line jumps on dense graphs ([#44](https://github.com/oxmark/oxmaid/issues/44)) ([6b04d44](https://github.com/oxmark/oxmaid/commit/6b04d447e50260327dd9d5eee1ae48b13ad671e0))

## [0.2.0](https://github.com/oxmark/oxmaid/compare/v0.1.0...v0.2.0) (2026-12-02)


### ⚠ BREAKING CHANGES

* **block:** render block diagrams exactly like Mermaid 12.3 ([#28](https://github.com/oxmark/oxmaid/issues/28))

### Features

* **agentflow:** render agentflow diagrams like Mermaid 12.3 ([#30](https://github.com/oxmark/oxmaid/issues/30)) ([596c517](https://github.com/oxmark/oxmaid/commit/596c51779b8de7e413b186e0b8efbe4a3f60cc04))
* **architecture:** render architecture diagrams exactly like Mermaid 12.3 ([#38](https://github.com/oxmark/oxmaid/issues/38)) ([5dfe3bb](https://github.com/oxmark/oxmaid/commit/5dfe3bbf3fa61e8e9d2493b0d583424c274e30f9))
* **block:** render block diagrams exactly like Mermaid 12.3 ([#28](https://github.com/oxmark/oxmaid/issues/28)) ([e26d333](https://github.com/oxmark/oxmaid/commit/e26d333131c6c06aff0ff2dd75a93d181cc00dcc))
* **c4:** render C4 diagrams exactly like Mermaid 12.3 ([#29](https://github.com/oxmark/oxmaid/issues/29)) ([163fdc4](https://github.com/oxmark/oxmaid/commit/163fdc4cfc50d472e7466a174a5645c99a692d85))
* **class:** render class diagrams like Mermaid 12.3 ([#41](https://github.com/oxmark/oxmaid/issues/41)) ([fdd3dfe](https://github.com/oxmark/oxmaid/commit/fdd3dfecba34bdb1e6d8a616791fc6a031c17bd0))
* **cynefin:** render cynefin diagrams exactly like Mermaid 12.3 ([#21](https://github.com/oxmark/oxmaid/issues/21)) ([e8feec6](https://github.com/oxmark/oxmaid/commit/e8feec6ffecdad9ec397d00454521f17c76c34d9))
* **elk:** port ELK Layered to Rust ([#43](https://github.com/oxmark/oxmaid/issues/43)) ([7532624](https://github.com/oxmark/oxmaid/commit/753262446453e434b5559738f82334bc99c77be9))
* **er:** render ER diagrams like Mermaid 12.3 ([#33](https://github.com/oxmark/oxmaid/issues/33)) ([5044d05](https://github.com/oxmark/oxmaid/commit/5044d05097b13b9c041ae7e69592fb8651dcb812))
* **event_modeling:** render event modeling diagrams exactly like Mermaid 12.3 ([#23](https://github.com/oxmark/oxmaid/issues/23)) ([f1138ab](https://github.com/oxmark/oxmaid/commit/f1138abd11343348da1999b3a22b8d7c2b56836a))
* **flowchart:** render flowchart diagrams like Mermaid 12.3 ([#40](https://github.com/oxmark/oxmaid/issues/40)) ([931bc89](https://github.com/oxmark/oxmaid/commit/931bc891d9b6f6daf8dd32dcc827c870ad206bed))
* **gantt:** render gantt diagrams exactly like Mermaid 12.3 ([#16](https://github.com/oxmark/oxmaid/issues/16)) ([5854838](https://github.com/oxmark/oxmaid/commit/58548381cfa55be50581e29efa576f63427bf65c))
* **gitgraph:** render gitgraph diagrams exactly like Mermaid 12.3 ([#27](https://github.com/oxmark/oxmaid/issues/27)) ([2ad4d25](https://github.com/oxmark/oxmaid/commit/2ad4d25b74f7258bac997be6c1c5f6e76e1601ca))
* **ishikawa:** render ishikawa diagrams exactly like Mermaid 12.3 ([#25](https://github.com/oxmark/oxmaid/issues/25)) ([06b14be](https://github.com/oxmark/oxmaid/commit/06b14be2025dbcba0f10d9bfe6ad9160df91fb2b))
* **journey:** render journey diagrams exactly like Mermaid 12.3 ([#14](https://github.com/oxmark/oxmaid/issues/14)) ([25031e2](https://github.com/oxmark/oxmaid/commit/25031e2cefe180eea8f47127735f0784bdb00d35))
* **kanban:** render kanban diagrams exactly like Mermaid 12.3 ([#26](https://github.com/oxmark/oxmaid/issues/26)) ([960b3d0](https://github.com/oxmark/oxmaid/commit/960b3d0b889088180aba32273e00cbc9d43c8fa8))
* **mindmap:** render mindmap diagrams exactly like Mermaid 12.3 ([#34](https://github.com/oxmark/oxmaid/issues/34)) ([3c4b887](https://github.com/oxmark/oxmaid/commit/3c4b8872d139b329748634b8f7bef0f52d15724b))
* **quadrant_chart:** render quadrant charts exactly like Mermaid 12.3 ([#13](https://github.com/oxmark/oxmaid/issues/13)) ([5a4f9fa](https://github.com/oxmark/oxmaid/commit/5a4f9faac40391e6d5f4da02a8dfc73817ecb4ba))
* **railroad:** render railroad diagrams exactly like Mermaid 12.3 ([#22](https://github.com/oxmark/oxmaid/issues/22)) ([cd31989](https://github.com/oxmark/oxmaid/commit/cd3198954e8b4cc2ba7372ad91f25cd4de6c12d6))
* render pie, info, packet and radar exactly like Mermaid 12.3 ([#12](https://github.com/oxmark/oxmaid/issues/12)) ([7a60955](https://github.com/oxmark/oxmaid/commit/7a60955ec5ef313cde0555c544367ea3d9f9b3d0))
* **requirement:** render requirement diagrams like Mermaid 12.3 ([#35](https://github.com/oxmark/oxmaid/issues/35)) ([62fe366](https://github.com/oxmark/oxmaid/commit/62fe366058d63dbb4d8abd446dc3524dfe468a13))
* **sankey:** render sankey diagrams exactly like Mermaid 12.3 ([#15](https://github.com/oxmark/oxmaid/issues/15)) ([b30962d](https://github.com/oxmark/oxmaid/commit/b30962d2e586d83da3fb61fa7f752cff568e42d6))
* **sequence:** render sequence diagrams exactly like Mermaid 12.3 ([#39](https://github.com/oxmark/oxmaid/issues/39)) ([94144d3](https://github.com/oxmark/oxmaid/commit/94144d378cdbcfc4670138c54c5ead531f4227d1))
* **state:** render state diagrams with Mermaid 12.3's DOM and styles ([#36](https://github.com/oxmark/oxmaid/issues/36)) ([d7878d3](https://github.com/oxmark/oxmaid/commit/d7878d307523d11c6af22e0ec2787ef7aff1d03e))
* **swimlane:** port Mermaid 12.3 swimlane layout and neo renderer ([#32](https://github.com/oxmark/oxmaid/issues/32)) ([cc8a32c](https://github.com/oxmark/oxmaid/commit/cc8a32ca3ea80d9f9fd1ba71d26e7cd2942b8e25))
* **timeline:** render timeline diagrams exactly like Mermaid 12.3 ([#20](https://github.com/oxmark/oxmaid/issues/20)) ([0b1a9d7](https://github.com/oxmark/oxmaid/commit/0b1a9d7c8ba237661eb64352c7523ba41404d49f))
* **tree_view:** render tree view diagrams exactly like Mermaid 12.3 ([#24](https://github.com/oxmark/oxmaid/issues/24)) ([2764548](https://github.com/oxmark/oxmaid/commit/2764548a81dc93d7ba579101ac4a3be7e6f3fb1e))
* **treemap:** render treemap diagrams exactly like Mermaid 12.3 ([#18](https://github.com/oxmark/oxmaid/issues/18)) ([0d6a44b](https://github.com/oxmark/oxmaid/commit/0d6a44bd79980b9ac12d3d795e9c5d2489fe4db4))
* **usecase:** render usecase diagrams like Mermaid 12.3 ([#37](https://github.com/oxmark/oxmaid/issues/37)) ([48da9fc](https://github.com/oxmark/oxmaid/commit/48da9fccda907b6d40d12b61a8ebdc656d472d00))
* **venn:** render venn diagrams like Mermaid 12.3 ([#31](https://github.com/oxmark/oxmaid/issues/31)) ([2c9ed4b](https://github.com/oxmark/oxmaid/commit/2c9ed4bc7c513d435996b170449f1d816eda60b9))
* **wardley:** render Wardley maps exactly like Mermaid 12.3 ([#19](https://github.com/oxmark/oxmaid/issues/19)) ([9d3b0ac](https://github.com/oxmark/oxmaid/commit/9d3b0ac68e8edd4b1fa002bec519cfb00555f21e))
* **xychart:** render XY charts exactly like Mermaid 12.3 ([#17](https://github.com/oxmark/oxmaid/issues/17)) ([51424f7](https://github.com/oxmark/oxmaid/commit/51424f7e711c5bb95435c04b50ed13722010b373))

## 0.1.0 (2026-12-01)


### Features

* **class:** port class diagrams from Mermaid 12.3 ([#6](https://github.com/oxmark/oxmaid/issues/6)) ([b3b61fa](https://github.com/oxmark/oxmaid/commit/b3b61fa16f12f7eb594ccde398a0622c53ce729e))
* **flowchart:** align with Mermaid 12.3 and its neo look ([#3](https://github.com/oxmark/oxmaid/issues/3)) ([52563e5](https://github.com/oxmark/oxmaid/commit/52563e5b8574ce5eb58d7d4962f8e6cd9709cbdc))
* port Mermaid flowcharts to Rust ([5b4c54c](https://github.com/oxmark/oxmaid/commit/5b4c54cb93e3fdd7bbaa5159848c88197c012df2))
* render the remaining Mermaid 12.3 diagram types ([#9](https://github.com/oxmark/oxmaid/issues/9)) ([87060e2](https://github.com/oxmark/oxmaid/commit/87060e28220d53e0b477ae4130232c063cdb1818))
* **sequence:** port sequence diagrams from Mermaid 12.3 ([#5](https://github.com/oxmark/oxmaid/issues/5)) ([86f11d4](https://github.com/oxmark/oxmaid/commit/86f11d49a11d7e1983c764abbbda0c0b4f3f0409))


### Bug Fixes

* address all 17 oxmaid audit findings ([#7](https://github.com/oxmark/oxmaid/issues/7)) ([5b9382f](https://github.com/oxmark/oxmaid/commit/5b9382fd9397e8de6707af702bb7b304fdd2ad8b))
* drop CSS expression() values from diagram styles ([#4](https://github.com/oxmark/oxmaid/issues/4)) ([d009fb3](https://github.com/oxmark/oxmaid/commit/d009fb3c468ac0ec420d498144fc375167a533a4))


### Performance Improvements

* speed up diagram rendering and benchmark the gains ([#8](https://github.com/oxmark/oxmaid/issues/8)) ([04ea0cb](https://github.com/oxmark/oxmaid/commit/04ea0cb7a74477bcdaf73920689f7291e570ad59))
