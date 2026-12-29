# Changelog

## [3.14.0](https://github.com/fx/tx/compare/v3.13.0...v3.14.0) (2026-12-29)


### Features

* **storage:** let plugins declare storage bounds ([#264](https://github.com/fx/tx/issues/264)) ([247fe34](https://github.com/fx/tx/commit/247fe34ce61e9b7bb20d79102f09c4351418ae35))

## [3.13.0](https://github.com/fx/tx/compare/v3.12.0...v3.13.0) (2026-12-27)


### Features

* **ui:** let a later background hide the images beneath it ([#262](https://github.com/fx/tx/issues/262)) ([9238749](https://github.com/fx/tx/commit/9238749d29643a1ef32fae5b4749c0cb6c99e10a))


### Bug Fixes

* **render:** draw every edge of an outline in one line ([#260](https://github.com/fx/tx/issues/260)) ([bbacd8c](https://github.com/fx/tx/commit/bbacd8c26f20e89270dae071a696bbb10634907a))

## [3.12.0](https://github.com/fx/tx/compare/v3.11.1...v3.12.0) (2026-12-27)


### Features

* **ui:** let a click target turn off the hover highlight ([#258](https://github.com/fx/tx/issues/258)) ([04b1c3b](https://github.com/fx/tx/commit/04b1c3b497fea5f2b731a33fcfd5d19a547bd718))

## [3.11.1](https://github.com/fx/tx/compare/v3.11.0...v3.11.1) (2026-12-26)


### Bug Fixes

* **update:** look up only the named items ([#256](https://github.com/fx/tx/issues/256)) ([ecba76e](https://github.com/fx/tx/commit/ecba76e505751a19899c1fd5814f57ff8f193c3a))

## [3.11.0](https://github.com/fx/tx/compare/v3.10.0...v3.11.0) (2026-12-26)


### Features

* **web:** say when a face needs a newer web ([#253](https://github.com/fx/tx/issues/253)) ([f15091f](https://github.com/fx/tx/commit/f15091f4f400d288cce9a71503eee218481d956c))


### Bug Fixes

* **web:** say why a face is held back ([#255](https://github.com/fx/tx/issues/255)) ([f8543b2](https://github.com/fx/tx/commit/f8543b2d8987cb226fd1aa1cf9199253d9605e79))

## [3.10.0](https://github.com/fx/tx/compare/v3.9.0...v3.10.0) (2026-12-26)


### Features

* **web:** let a face keep state in its address ([#250](https://github.com/fx/tx/issues/250)) ([1428898](https://github.com/fx/tx/commit/142889854fcac27ba3036cc940ad10f4c5eae78f))


### Bug Fixes

* **theme:** keep every role legible on the cursor bar ([#248](https://github.com/fx/tx/issues/248)) ([6cfed0a](https://github.com/fx/tx/commit/6cfed0a7f816a51385112ad33d525a6f33f27658))
* **theme:** keep text and the active row visible on the cursor bar ([#251](https://github.com/fx/tx/issues/251)) ([a28f48a](https://github.com/fx/tx/commit/a28f48a5963ce9fa6a450f40395c084e153f89ba))
* **ui:** draw an image's placeholder for the background it is on ([#252](https://github.com/fx/tx/issues/252)) ([589fa06](https://github.com/fx/tx/commit/589fa0682db113e311cf119204704269f4925b3d))

## [3.9.0](https://github.com/fx/tx/compare/v3.8.0...v3.9.0) (2026-12-26)


### Features

* **theme:** draw a hue on the cursor bar in the background colour ([#245](https://github.com/fx/tx/issues/245)) ([bb91fcf](https://github.com/fx/tx/commit/bb91fcf558f981777a63a30152f5619ee64c3d3a))
* **theme:** draw state in colour ([#246](https://github.com/fx/tx/issues/246)) ([1543ea8](https://github.com/fx/tx/commit/1543ea814a4282d67bf4cbf9a36a007b55845e30))
* **web:** give a face the whole events of an event stream ([#241](https://github.com/fx/tx/issues/241)) ([3ccb9f1](https://github.com/fx/tx/commit/3ccb9f1fbd55b0514a28b339cdca248be23b27d4))
* **web:** let the first load of a face wait for its watch ([#244](https://github.com/fx/tx/issues/244)) ([6ef16ab](https://github.com/fx/tx/commit/6ef16abf5e40a5310c38241c38098e490d904564))
* **web:** say why the live updates of a face are off ([#239](https://github.com/fx/tx/issues/239)) ([59e5d6a](https://github.com/fx/tx/commit/59e5d6ae468832a2bd6cc57d325a3a58d97076a1))


### Bug Fixes

* **plugins:** look for a client that left before answering it ([#242](https://github.com/fx/tx/issues/242)) ([4b679f9](https://github.com/fx/tx/commit/4b679f93489aa8e9cfb71ce2a8fd55adb7e1b0bf))
* **plugins:** record only the reach an approval showed ([#240](https://github.com/fx/tx/issues/240)) ([f99d947](https://github.com/fx/tx/commit/f99d94749652796e89f365da4f8b387728ffa512))

## [3.8.0](https://github.com/fx/tx/compare/v3.7.0...v3.8.0) (2026-12-26)


### Features

* **plugin:** let a browser module declare its own uses ([#235](https://github.com/fx/tx/issues/235)) ([9096dcc](https://github.com/fx/tx/commit/9096dcc6769418475f0d03548861606b255a6a5b))
* **web:** hold back only a face for what only it uses ([#237](https://github.com/fx/tx/issues/237)) ([b56fb05](https://github.com/fx/tx/commit/b56fb058b4a1e64ef1b246282960ba964cce1ed6))

## [3.7.0](https://github.com/fx/tx/compare/v3.6.0...v3.7.0) (2026-12-25)


### Features

* **plugins:** add notes, an example with a server and a face ([#233](https://github.com/fx/tx/issues/233)) ([d40c6f0](https://github.com/fx/tx/commit/d40c6f0acd3ce2a018f0e76221592fac7daf8c97))
* **web:** find and open plugins from the launcher and a palette ([#232](https://github.com/fx/tx/issues/232)) ([d047374](https://github.com/fx/tx/commit/d047374ceb1c8e8d7e6cf64683e610aa9e164557))
* **web:** give faces tx.fetch ([#225](https://github.com/fx/tx/issues/225)) ([e95e17c](https://github.com/fx/tx/commit/e95e17cec05942f0f6e3ec8e0ce65b23ca0366f9))
* **web:** give faces tx.storage ([#224](https://github.com/fx/tx/issues/224)) ([42b9f28](https://github.com/fx/tx/commit/42b9f2816006842db0670a79d6a25634fe6edbc0))
* **web:** keep a value of a face current with useLive ([#226](https://github.com/fx/tx/issues/226)) ([7a774bd](https://github.com/fx/tx/commit/7a774bd57c9d8acb7686888b578678f81d6f0513))
* **web:** print the declarations a face is checked against ([#234](https://github.com/fx/tx/issues/234)) ([b51db31](https://github.com/fx/tx/commit/b51db31a4bf604eabf10765bf526db95d5794b05))
* **web:** relay the requests of faces and keep credentials ([#221](https://github.com/fx/tx/issues/221)) ([5b7bb46](https://github.com/fx/tx/commit/5b7bb46551c77c638fb71274767fc823692dba7c))
* **web:** tell an open page when its plugins change ([#227](https://github.com/fx/tx/issues/227)) ([3e39602](https://github.com/fx/tx/commit/3e39602a7884e11823b5d57c97e578ef748dab6d))
* **web:** update a marketplace on an authenticated push ([#228](https://github.com/fx/tx/issues/228)) ([14ec64d](https://github.com/fx/tx/commit/14ec64dcbfe927c0a1389cde98498d738f4f679f))


### Bug Fixes

* **plugins:** bound a run by what it computes, not by elapsed time ([#230](https://github.com/fx/tx/issues/230)) ([bed94f2](https://github.com/fx/tx/commit/bed94f278eda23ad32902a9ce227844f5607cc61))
* **updates:** name a failed write of the downloaded executable ([#222](https://github.com/fx/tx/issues/222)) ([770ab7e](https://github.com/fx/tx/commit/770ab7eecd8088db5624941d963b736701273c29))
* **web:** keep the server running while it hashes a push ([#229](https://github.com/fx/tx/issues/229)) ([2cf9f3b](https://github.com/fx/tx/commit/2cf9f3bfc5be2217da8ebfdc2f3bb325d76d4a03))

## [3.6.0](https://github.com/fx/tx/compare/v3.5.0...v3.6.0) (2026-12-25)


### Features

* **plugins:** give a served face its page, links and tx:web ([#216](https://github.com/fx/tx/issues/216)) ([00a99a1](https://github.com/fx/tx/commit/00a99a1b26c8bab0919c39810fe765c1c0124ea8))
* **plugins:** make the repository a marketplace with a launcher ([#208](https://github.com/fx/tx/issues/208)) ([744b3ff](https://github.com/fx/tx/commit/744b3ffc49964acacbe8b8ac1a5dfcd2109f2328))
* **plugins:** offer tx web in the standard marketplace ([#219](https://github.com/fx/tx/issues/219)) ([9f75a92](https://github.com/fx/tx/commit/9f75a928da606e3ef60360a4a69e4d510090a8c0))
* **plugins:** say why a web face cannot be loaded ([#217](https://github.com/fx/tx/issues/217)) ([73b1a67](https://github.com/fx/tx/commit/73b1a67549dca10f45777b334c26f3671285200a))
* **plugins:** serve plugins' faces and files with tx web ([#213](https://github.com/fx/tx/issues/213)) ([1d4bdb7](https://github.com/fx/tx/commit/1d4bdb7caefa6d2904442b2fdd211a50c2dabc8c))


### Bug Fixes

* **drive:** send a command's reply before tx exits ([#214](https://github.com/fx/tx/issues/214)) ([8bf4f3d](https://github.com/fx/tx/commit/8bf4f3d3f205d1f8b0afecdc1151797b04b3b131))
* **plugins:** give a listener "/" for a whole URL without a path ([#215](https://github.com/fx/tx/issues/215)) ([be64b6d](https://github.com/fx/tx/commit/be64b6dca6a896612cb8194f7f1e3328e0cf99ad))
* **ui:** act at once on what a plugin asks as a select submits ([#218](https://github.com/fx/tx/issues/218)) ([5b05baa](https://github.com/fx/tx/commit/5b05baa5bc511760984d5e9f32ecf2c1767e565a))
* **updates:** select past a tip that declares unknown capabilities ([#220](https://github.com/fx/tx/issues/220)) ([d322d0f](https://github.com/fx/tx/commit/d322d0fd2897521568ea8b40746f21639dd86f3c))

## [3.5.0](https://github.com/fx/tx/compare/v3.4.0...v3.5.0) (2026-12-25)


### Features

* **plugins:** compress an answer with gzip ([#192](https://github.com/fx/tx/issues/192)) ([c2f2aa1](https://github.com/fx/tx/commit/c2f2aa10f9d56f2640370f9cb289e56baf94292b))
* **plugins:** let a plugin accept HTTP requests ([#189](https://github.com/fx/tx/issues/189)) ([91769da](https://github.com/fx/tx/commit/91769dab83cb73d5d14c0b278a56a6df8a3b33ef))
* **plugins:** narrow a fetch request to given origins ([#206](https://github.com/fx/tx/issues/206)) ([80b899d](https://github.com/fx/tx/commit/80b899d8979a6a8d54755cab6e55878d7e78e70d))


### Bug Fixes

* **desktop:** count lines as the engine does when locating an error ([#187](https://github.com/fx/tx/issues/187)) ([3089fed](https://github.com/fx/tx/commit/3089fed26ab8ed99e742346e24f448acb120d188))
* **plugins:** bound the chunks a stream holds for its plugin ([#205](https://github.com/fx/tx/issues/205)) ([1db7b00](https://github.com/fx/tx/commit/1db7b00815b2a8547ecd4d89755525f285568a9a))
* **plugins:** drop keys pressed before F8 instead of replaying them ([#199](https://github.com/fx/tx/issues/199)) ([0ee6416](https://github.com/fx/tx/commit/0ee6416266a829ee75a1c1e271e09df19adcd06b))
* **plugins:** keep a quit that arrives as a reload finishes ([#188](https://github.com/fx/tx/issues/188)) ([63d353e](https://github.com/fx/tx/commit/63d353ec6d8a2f5fd20c366805593f5e044c75a4))

## [3.4.0](https://github.com/fx/tx/compare/v3.3.0...v3.4.0) (2026-12-24)


### Features

* **plugins:** let a plugin declare a browser module ([#171](https://github.com/fx/tx/issues/171)) ([f6543b8](https://github.com/fx/tx/commit/f6543b859bc7817cc2885b3020611e72a6a1f0b7))
* **plugins:** let a plugin get a module as JavaScript ([#176](https://github.com/fx/tx/issues/176)) ([5107510](https://github.com/fx/tx/commit/5107510abd20bb9d19debc4a74f56f777234456e))
* **plugins:** let a plugin list and read installed marketplaces ([#175](https://github.com/fx/tx/issues/175)) ([59830d8](https://github.com/fx/tx/commit/59830d82505bc680bc1bb56f1f696c99f06ffef7))
* **plugins:** let a plugin update a marketplace ([#180](https://github.com/fx/tx/issues/180)) ([c16ecba](https://github.com/fx/tx/commit/c16ecbacaffd9ae76b224f7e9ea4b4446d184d5e))
* **updates:** apply one update of a marketplace at a time ([#178](https://github.com/fx/tx/issues/178)) ([a92cc26](https://github.com/fx/tx/commit/a92cc26ea12a9e2b4b9b383ae5a5fb981965d6de))
* **updates:** validate an update before its checkout moves ([#173](https://github.com/fx/tx/issues/173)) ([6e49a54](https://github.com/fx/tx/commit/6e49a5478788b255a5b4908212e2ff8e72b671c0))
* **web:** carry arguments in a web address ([#172](https://github.com/fx/tx/issues/172)) ([1042373](https://github.com/fx/tx/commit/1042373ce285ed03f5bb3e4f9f0bd4e3000487b1))


### Bug Fixes

* **drive:** make a wait after F8 answer with the reloaded screen ([#181](https://github.com/fx/tx/issues/181)) ([32e87ce](https://github.com/fx/tx/commit/32e87ce486b6cafc441183743cd2a1f1f55e802b))
* **plugins:** slow a stream to its reader on the desktop ([#184](https://github.com/fx/tx/issues/184)) ([a7af0b8](https://github.com/fx/tx/commit/a7af0b86c33784c9c6c1bf9238b0a123e9c19fc4))
* **web:** count every line end when locating an error ([#183](https://github.com/fx/tx/issues/183)) ([b477aeb](https://github.com/fx/tx/commit/b477aeb1e56fd3c783238439cd849f755eb340c4))
* **web:** slow a stream to its reader in the page ([#185](https://github.com/fx/tx/issues/185)) ([9066403](https://github.com/fx/tx/commit/9066403bdd7eec34635b9c084d9eec335fb667d7))


### Performance Improvements

* **ui:** deliver waiting results before asking for a description ([#179](https://github.com/fx/tx/issues/179)) ([e2beeab](https://github.com/fx/tx/commit/e2beeab22dcd2854424b4259cea1a0a8b6f47e2a))
* **ui:** reuse the description when view returns the same frozen object ([#182](https://github.com/fx/tx/issues/182)) ([1456a1b](https://github.com/fx/tx/commit/1456a1b738dc3eb911265ca2225b910b4adea09e))

## [3.3.0](https://github.com/fx/tx/compare/v3.2.0...v3.3.0) (2026-12-24)


### Features

* **ui:** deliver the mouse wheel to plugins ([#163](https://github.com/fx/tx/issues/163)) ([8f91a94](https://github.com/fx/tx/commit/8f91a94277aff72474a8b3ad05dcc2fd45a8ad18))


### Performance Improvements

* **plugin:** check and copy plain data in one walk ([#164](https://github.com/fx/tx/issues/164)) ([552284f](https://github.com/fx/tx/commit/552284f56b183668b83fd3ceb19136ba9d01473d))

## [3.2.0](https://github.com/fx/tx/compare/v3.1.0...v3.2.0) (2026-12-20)


### Features

* **plugin:** let plugins declare their memory and fetch response bounds ([#160](https://github.com/fx/tx/issues/160)) ([07d21b4](https://github.com/fx/tx/commit/07d21b421fcdd9c43369f61ceabe49509daa347d))

## [3.1.0](https://github.com/fx/tx/compare/v3.0.0...v3.1.0) (2026-12-19)


### Features

* **plugin:** accept bytes as exec stdin ([#152](https://github.com/fx/tx/issues/152)) ([25c3f8a](https://github.com/fx/tx/commit/25c3f8a71bcd5b5d7e4130005e33fd872fa0e9a2))
* **plugin:** add tx.audio to play sound ([#155](https://github.com/fx/tx/issues/155)) ([d08d4d0](https://github.com/fx/tx/commit/d08d4d0cb44ec56368cbb04512e2bc868c55b4db))
* **plugin:** add tx.spawn to feed a running program ([#154](https://github.com/fx/tx/issues/154)) ([188699a](https://github.com/fx/tx/commit/188699a294016d671c97750a204f159a3ccbe00e))
* **web:** play tx.audio through web audio ([#156](https://github.com/fx/tx/issues/156)) ([1d22786](https://github.com/fx/tx/commit/1d227869ccae1b20022aeadd26be1c614d67788a))


### Bug Fixes

* **plugin:** share one audio output across desktop plugins ([#158](https://github.com/fx/tx/issues/158)) ([2268dd4](https://github.com/fx/tx/commit/2268dd42623c61e6d8bfe605f5302a44f6643afc))


### Performance Improvements

* **plugin:** pass bytes to the desktop host as a typed array ([#157](https://github.com/fx/tx/issues/157)) ([1a83c2e](https://github.com/fx/tx/commit/1a83c2e12109d1966af517490210f2f0cfa6da3d))
* **plugin:** pass request bytes from the web worker to the page as bytes ([#159](https://github.com/fx/tx/issues/159)) ([4b8f69c](https://github.com/fx/tx/commit/4b8f69cc39c0acb1d46fda66f872713671290356))

## [3.0.0](https://github.com/fx/tx/compare/v2.2.1...v3.0.0) (2026-12-17)


### ⚠ BREAKING CHANGES

* tx 2 is removed. The @fx/tx package ships the tx 3 executable for x64 Linux and tx.d.ts, and no longer exports the tx 2 subpaths; tx 2 plugins must be rewritten for tx 3 (see docs/manual/plugins.md, "Migrating from tx 2").

### Features

* bootstrap the tx 3 rust host and its validation gates ([#103](https://github.com/fx/tx/issues/103)) ([fe005d4](https://github.com/fx/tx/commit/fe005d48e8d1fae0f674efdb0ed14549e58bd3b2))
* **cli:** launch tx from the command line and open on the home screen ([#111](https://github.com/fx/tx/issues/111)) ([a76f5dc](https://github.com/fx/tx/commit/a76f5dcf5d4801a773a3938049ae2c3ad928185d))
* **control:** drive tx without a window ([#143](https://github.com/fx/tx/issues/143)) ([f4d739c](https://github.com/fx/tx/commit/f4d739cb2de2979651f84d5a0019b59c4ba2014c))
* **market:** add, list, remove, install and export marketplaces ([#106](https://github.com/fx/tx/issues/106)) ([21ab913](https://github.com/fx/tx/commit/21ab913d269f96b7f823d81fef41fc15d18462b1))
* **market:** let a plugin allow any origin ([#134](https://github.com/fx/tx/issues/134)) ([3e864fc](https://github.com/fx/tx/commit/3e864fc95b546b77de394c7ad7d9737918fb52c5))
* **plugin:** give plugins a stop notice ([#140](https://github.com/fx/tx/issues/140)) ([b080cc3](https://github.com/fx/tx/commit/b080cc3019ae79f567ffdb0d1728eecf7983ae1a))
* **plugin:** grant declared capabilities after approval ([#113](https://github.com/fx/tx/issues/113)) ([bf017a7](https://github.com/fx/tx/commit/bf017a740517131432554072d585ff8e40ecc362))
* **plugin:** keep plugin values out of the config document ([#127](https://github.com/fx/tx/issues/127)) ([dcd8469](https://github.com/fx/tx/commit/dcd8469a18df905d30fce8f2be0909f5f36e6e57))
* **plugin:** let plugins keep values between runs ([#116](https://github.com/fx/tx/issues/116)) ([1385fc7](https://github.com/fx/tx/commit/1385fc7efbeb32dd9148adae6637639282fa8cb9))
* **plugin:** let plugins open addresses with tx.browse ([#136](https://github.com/fx/tx/issues/136)) ([1babf87](https://github.com/fx/tx/commit/1babf87a5912445f4bc6aafcc8ce0af6834673eb))
* **plugin:** let plugins provide capabilities that other plugins use ([#117](https://github.com/fx/tx/issues/117)) ([a39c563](https://github.com/fx/tx/commit/a39c5635cdbd030a1ab9381f0588ca85de43486c))
* **plugin:** let plugins sleep with tx.sleep ([#126](https://github.com/fx/tx/issues/126)) ([9459e85](https://github.com/fx/tx/commit/9459e85637a3061208b266ffe7f8d6c8208dc6a0))
* **plugin:** run each plugin from TypeScript source in its own bounded isolate ([#107](https://github.com/fx/tx/issues/107)) ([d570f5c](https://github.com/fx/tx/commit/d570f5c1ce9613ea5ba895bb078406b60fee7d1d))
* **plugin:** stream fetch responses ([#129](https://github.com/fx/tx/issues/129)) ([fe94cf5](https://github.com/fx/tx/commit/fe94cf5de8359a409224ea962b73d383ee32e1b8))
* prepare the tx 3 release and remove tx 2 ([#119](https://github.com/fx/tx/issues/119)) ([495e9e2](https://github.com/fx/tx/commit/495e9e29bd98042c7ab6b2a82db8e0b0f1714d20))
* trace the window, publish llms.txt and drive the release check ([#144](https://github.com/fx/tx/issues/144)) ([bb82d51](https://github.com/fx/tx/commit/bb82d5159455cc1fd58da43280a574f81a779c65))
* **ui:** add a spinner node the host turns on its clock ([#128](https://github.com/fx/tx/issues/128)) ([a3fca36](https://github.com/fx/tx/commit/a3fca36cab3d27d50434ad8d15b7b8e2ecbd2ebd))
* **ui:** deliver clicks and hovering to the nodes that ask for them ([#122](https://github.com/fx/tx/issues/122)) ([73f1d1f](https://github.com/fx/tx/commit/73f1d1f5f4599699dd12d60b2d83ef94e364129a))
* **ui:** deliver pasted text to a screen's paste handler ([#125](https://github.com/fx/tx/issues/125)) ([7d5d58b](https://github.com/fx/tx/commit/7d5d58bfd07605b2facf16de81365968addea0c6))
* **ui:** draw rules, layers, rounding, outlines and padding ([#121](https://github.com/fx/tx/issues/121)) ([57c00b5](https://github.com/fx/tx/commit/57c00b50394d077b89dab429aa9fb62cf56a2ce9))
* **ui:** lay out, select and print grids ([#114](https://github.com/fx/tx/issues/114)) ([d4b4676](https://github.com/fx/tx/commit/d4b4676442654a7ade5eef03d1e779dd274c6475))
* **ui:** let plugins ask through select and input dialogs ([#112](https://github.com/fx/tx/issues/112)) ([6804805](https://github.com/fx/tx/commit/680480575fa511d7510a7e32ac79865a6b77bb65))
* **ui:** open links on nodes ([#133](https://github.com/fx/tx/issues/133)) ([ee14c41](https://github.com/fx/tx/commit/ee14c415e452d37e45268e4e7de175d3b4c5c57c))
* **ui:** render a plugin's description as a drawn desktop screen ([#108](https://github.com/fx/tx/issues/108)) ([df2fb08](https://github.com/fx/tx/commit/df2fb086c0928d8bbcba2c0d691604b48d08e35c))
* **ui:** select cells with the pointer and copy them as text ([#123](https://github.com/fx/tx/issues/123)) ([6c07b0d](https://github.com/fx/tx/commit/6c07b0dc5900d74b95325811de282b495432a2db))
* **ui:** show remote images from approved https origins ([#137](https://github.com/fx/tx/issues/137)) ([de99e03](https://github.com/fx/tx/commit/de99e030e2852066822e4349e5a346939629b9fd))
* **ui:** size images by their proportions ([#135](https://github.com/fx/tx/issues/135)) ([bced8be](https://github.com/fx/tx/commit/bced8bea90b1d198fc7d038c67d41231de2e7cd2))
* **ui:** theme the application through named colour variables ([#109](https://github.com/fx/tx/issues/109)) ([9a15536](https://github.com/fx/tx/commit/9a155361bea577e119d9c81bd105291919226a70))
* **update:** keep tx and its marketplaces current with tx update ([#115](https://github.com/fx/tx/issues/115)) ([2d02adc](https://github.com/fx/tx/commit/2d02adc7350c00741c2fa7d66543dbfefaacc3ee))
* **web:** run tx in the browser with plugins in a locked-down worker ([#110](https://github.com/fx/tx/issues/110)) ([e450232](https://github.com/fx/tx/commit/e45023249b7fd25f253ddaea78484e5a1f85b6c6))


### Bug Fixes

* **plugin:** stop charging web worker start-up to the plugin time bound ([#118](https://github.com/fx/tx/issues/118)) ([98d7fc4](https://github.com/fx/tx/commit/98d7fc45383c417de517cc42be411a813989dbc1))
* **ui:** answer a run of queued wake-ups with one frame ([#142](https://github.com/fx/tx/issues/142)) ([538d8b1](https://github.com/fx/tx/commit/538d8b1a8c1555c4a5e901d795827383601fcffd))

## [2.2.1](https://github.com/fx/tx/compare/v2.2.0...v2.2.1) (2026-10-28)


### Bug Fixes

* **ci:** harden dependencies and validate all application code ([#94](https://github.com/fx/tx/issues/94)) ([fbe9ab9](https://github.com/fx/tx/commit/fbe9ab9707d1649c9eb7e81e9dad170dad58d85d))
* **runtime:** serialize config writes and animate nested input carets ([#95](https://github.com/fx/tx/issues/95)) ([9eb21c4](https://github.com/fx/tx/commit/9eb21c4f3ac4c021aa03e23ba7d141e99bd18961))

## [2.2.0](https://github.com/fx/tx/compare/v2.1.0...v2.2.0) (2026-10-18)


### Features

* **dialogs:** paint rows to their own width and let a host hide key hints ([#92](https://github.com/fx/tx/issues/92)) ([4fedcc0](https://github.com/fx/tx/commit/4fedcc0a886301e9c851012de72774150714bdde))

## [2.1.0](https://github.com/fx/tx/compare/v2.0.0...v2.1.0) (2026-10-18)


### Features

* **dialogs:** add embeddable select and input components ([#88](https://github.com/fx/tx/issues/88)) ([95e27cf](https://github.com/fx/tx/commit/95e27cfe33cea95994833ba5651afa9d93ae33e6))
* **dialogs:** add multi-select columns ([#90](https://github.com/fx/tx/issues/90)) ([f812737](https://github.com/fx/tx/commit/f812737d72fb1047076e9a69efb2d44ad8c6eb53))
* **grid:** add embeddable grid component ([#86](https://github.com/fx/tx/issues/86)) ([38e4299](https://github.com/fx/tx/commit/38e429911c2f7664d8e9f4050520ff755832efab))
* **grid:** add embeddable select grid component ([#89](https://github.com/fx/tx/issues/89)) ([5b3e3ad](https://github.com/fx/tx/commit/5b3e3ade3ca669c18cfaca121ef52cef25ba0963))


### Bug Fixes

* **dialogs:** take every tick, answer chunked Enter, and paint every row ([#91](https://github.com/fx/tx/issues/91)) ([c541514](https://github.com/fx/tx/commit/c541514bb6e6dd525a705454461edc70335dadce))

## [2.0.0](https://github.com/fx/tx/compare/v1.8.0...v2.0.0) (2026-10-10)


### ⚠ BREAKING CHANGES

* **deps:** plugins render with the host's Ink 8 and React 19.3. Ink 8 requires React 19.3 or newer; <Box> minWidth and maxWidth accept numbers only; stdin, stdout and stderr in render() options and in useStdin, useStdout and useStderr are typed as generic Node streams, so TTY-only members such as stdout.columns are gone from those types (use useWindowSize); and useInput no longer receives control sequences that map to no key, such as mouse reports, focus in/out and cursor-position reports, which are now discarded.

### Features

* **deps:** upgrade to Ink 8 and React 19.3 ([#79](https://github.com/fx/tx/issues/79)) ([4774d42](https://github.com/fx/tx/commit/4774d42c8b2d1e284c5a08200f41636ac2eb7b1f))
* **marketplace:** install the newest version compatible with the running tx ([#83](https://github.com/fx/tx/issues/83)) ([a46f01b](https://github.com/fx/tx/commit/a46f01bc73d213c984e958d7c106df8f27ceb2f0))
* **marketplace:** refuse marketplaces whose tx range excludes the running tx ([#82](https://github.com/fx/tx/issues/82)) ([e3a872a](https://github.com/fx/tx/commit/e3a872ada76519ab56699bc9bb8248d5b8b14bd5))


### Performance Improvements

* build React for production and cache text widths ([#84](https://github.com/fx/tx/issues/84)) ([df48d7f](https://github.com/fx/tx/commit/df48d7f84adc14bbd2226bfb336ccadcf697799a))

## [1.8.0](https://github.com/fx/tx/compare/v1.7.0...v1.8.0) (2026-10-01)


### Features

* **release:** publish a linux arm64 executable ([#77](https://github.com/fx/tx/issues/77)) ([cfb95e1](https://github.com/fx/tx/commit/cfb95e1de2f6d925f1942ad426a955ceaf1a97f5))

## [1.7.0](https://github.com/fx/tx/compare/v1.6.1...v1.7.0) (2026-09-06)


### Features

* **config:** publish the config contract at its registry key ([#75](https://github.com/fx/tx/issues/75)) ([dea5355](https://github.com/fx/tx/commit/dea535553ca34997d97cdad47a6e9ee7a312f53e))
* **demo:** ship extensionless demo showcasing all dialog features ([#63](https://github.com/fx/tx/issues/63)) ([d54145c](https://github.com/fx/tx/commit/d54145c8790d0274663e1491eec6170185ea7961))
* **dialogs:** add multi-cell select rows and column headers ([#70](https://github.com/fx/tx/issues/70)) ([e071364](https://github.com/fx/tx/commit/e071364215cd0c1b5ce06fed585a9d7cb0a8ecd4))
* **dialogs:** cascade sub-dialogs as stacked shadowed panels ([#61](https://github.com/fx/tx/issues/61)) ([21659a3](https://github.com/fx/tx/commit/21659a3bb4fb8893f33c89b0cab4e940b32d5ff0))
* **dialogs:** publish the dialogs contract at its registry key ([#76](https://github.com/fx/tx/issues/76)) ([47b10a4](https://github.com/fx/tx/commit/47b10a4a2b4bc89fb30e51e46d638896cc04bb25))
* **dialogs:** render sub-dialogs as columns of one panel ([#64](https://github.com/fx/tx/issues/64)) ([14d35ed](https://github.com/fx/tx/commit/14d35ed82a70ae078569e8ee4e22280cfdbdce02))
* **grid:** add the grid plugin for aligned printed output ([#69](https://github.com/fx/tx/issues/69)) ([c9c2912](https://github.com/fx/tx/commit/c9c29127b2837e24c6065c1488796c7366dce668))
* **grid:** drive grid rows as a select with per-row actions ([#71](https://github.com/fx/tx/issues/71)) ([e3111c4](https://github.com/fx/tx/commit/e3111c4d9e0258a792b910e7f0925a73e10cc704))
* **grid:** publish the grid contract at its registry key ([#74](https://github.com/fx/tx/issues/74)) ([1ee5e3b](https://github.com/fx/tx/commit/1ee5e3b40b416ad0bfa9becc9c21aa4008b4a7d3))
* **theme:** add theme variables and move dialogs behind them ([#68](https://github.com/fx/tx/issues/68)) ([ce8b428](https://github.com/fx/tx/commit/ce8b428d205598a8ffebbcc0c3737f9dd9ce94e4))
* **theme:** publish the theming contract at its registry key ([#73](https://github.com/fx/tx/issues/73)) ([4cdfc59](https://github.com/fx/tx/commit/4cdfc5992df6527bf593ed341e754b4d7ea76b9b))


### Bug Fixes

* **dialogs:** guarantee a cell's width by construction ([#66](https://github.com/fx/tx/issues/66)) ([139e185](https://github.com/fx/tx/commit/139e185499cfa1aee8a2200ae671f50d51639aa6))

## [1.6.1](https://github.com/fx/tx/compare/v1.6.0...v1.6.1) (2026-09-02)


### Bug Fixes

* **executable:** exempt and verify the delegated tx self-update ([#58](https://github.com/fx/tx/issues/58)) ([5149690](https://github.com/fx/tx/commit/51496907aa8bba4cc013ae4a9819c6595169ac3b))

## [1.6.0](https://github.com/fx/tx/compare/v1.5.0...v1.6.0) (2026-09-02)


### Features

* **dialogs:** add a type-to-filter to select ([#53](https://github.com/fx/tx/issues/53)) ([d0f7618](https://github.com/fx/tx/commit/d0f7618e445d80feb03cc99c66f3e28d0a9ddee7))
* **dialogs:** animate the caret, overflow indicator, and confirmation ([#57](https://github.com/fx/tx/issues/57)) ([420315d](https://github.com/fx/tx/commit/420315d69d72ea29beba53eb1e9230c9526ca23e))
* **dialogs:** frame dialogs in a Norton Commander panel ([#56](https://github.com/fx/tx/issues/56)) ([df775e3](https://github.com/fx/tx/commit/df775e3554a5a703122fd9538d50f9230005c7e0))
* **dialogs:** window the select option list and extend its navigation ([#55](https://github.com/fx/tx/issues/55)) ([5292519](https://github.com/fx/tx/commit/5292519f060a1aa57404e9c35eba0d645d9a1a2b))

## [1.5.0](https://github.com/fx/tx/compare/v1.4.0...v1.5.0) (2026-09-01)


### Features

* add bundled config capability ([#46](https://github.com/fx/tx/issues/46)) ([648f5f5](https://github.com/fx/tx/commit/648f5f5e1238ac46784c96768e92e399b7bee02b))
* **marketplace:** install configured marketplaces ([#49](https://github.com/fx/tx/issues/49)) ([995c7a9](https://github.com/fx/tx/commit/995c7a9fc7cebeee12ac8570e555bd329861a6d4))
* **marketplace:** pin marketplace versions ([#47](https://github.com/fx/tx/issues/47)) ([9e16710](https://github.com/fx/tx/commit/9e1671054b0488bf1b6d23d8d62f8b12d06d667a))
* **marketplace:** rederive sparse update footprint ([#51](https://github.com/fx/tx/issues/51)) ([369bf40](https://github.com/fx/tx/commit/369bf40ef0a7948eaaf822e64f14b082fed407e4))
* **marketplace:** reduce install retrieval ([#50](https://github.com/fx/tx/issues/50)) ([386d41b](https://github.com/fx/tx/commit/386d41b8600c32a43ec3150815dce85de26f5b72))

## [1.4.0](https://github.com/fx/tx/compare/v1.3.0...v1.4.0) (2026-08-29)


### Features

* **dialogs:** add a text input dialog ([#41](https://github.com/fx/tx/issues/41)) ([cd2110d](https://github.com/fx/tx/commit/cd2110dcd66af7de2b26d04f76413bb00f35fe30))
* **dialogs:** compose select with text input ([#43](https://github.com/fx/tx/issues/43)) ([5cb7be3](https://github.com/fx/tx/commit/5cb7be3cdc0fc5ae7ebca98b5565f032963b71c8))

## [1.3.0](https://github.com/fx/tx/compare/v1.2.0...v1.3.0) (2026-08-22)


### Features

* **dialogs:** add bundled select provider ([#39](https://github.com/fx/tx/issues/39)) ([0c56587](https://github.com/fx/tx/commit/0c565878f58d875d58031766a2aa4b16ee0c0258))
* **marketplace:** update installed marketplaces ([#35](https://github.com/fx/tx/issues/35)) ([c2e27ff](https://github.com/fx/tx/commit/c2e27ffda7117daa313908f3829fc29a466c13d1))
* **plugins:** add generic capability registry ([#38](https://github.com/fx/tx/issues/38)) ([551197e](https://github.com/fx/tx/commit/551197e4bf3209780e5d7e2b0db3b78ddd3ebcff))
* **site:** add the tx landing page and publish it to GitHub Pages ([#36](https://github.com/fx/tx/issues/36)) ([904da23](https://github.com/fx/tx/commit/904da23cb27b264611aaa0d3ba685025b5de0885))
* **update:** add a generic update lifecycle and the tx update command ([#32](https://github.com/fx/tx/issues/32)) ([158845a](https://github.com/fx/tx/commit/158845a72cd2e33c2b74be11953579211a1bcd91))
* **update:** update the tx executable ([#34](https://github.com/fx/tx/issues/34)) ([b869b94](https://github.com/fx/tx/commit/b869b944627dc7fde327aedd5987ffd7435b9da8))

## [1.2.0](https://github.com/fx/tx/compare/v1.1.0...v1.2.0) (2026-08-08)


### Features

* **marketplace:** retry a failed HTTPS clone over SSH ([#28](https://github.com/fx/tx/issues/28)) ([1b6b380](https://github.com/fx/tx/commit/1b6b3803ab0cfe74a7dce943cbbaafee38063a02))


### Bug Fixes

* **marketplace:** resolve plugin dependencies by Node's rules ([#31](https://github.com/fx/tx/issues/31)) ([aa7c7e6](https://github.com/fx/tx/commit/aa7c7e64d3c10f484c9c786823d2a6b3a5c75134))

## [1.1.0](https://github.com/fx/tx/compare/v1.0.0...v1.1.0) (2026-08-07)


### Features

* **marketplace:** add local directories as live marketplace sources ([#27](https://github.com/fx/tx/issues/27)) ([b4c5c22](https://github.com/fx/tx/commit/b4c5c228bf0e713de166ae23ceff149f7f44b9d2))
* **marketplace:** discover and list referenced marketplaces ([#25](https://github.com/fx/tx/issues/25)) ([f8ae7c2](https://github.com/fx/tx/commit/f8ae7c2949e8d5cadd0110b75ac5b3a1290febbe))

## 1.0.0 (2026-08-05)


### Features

* add core command dispatcher ([#3](https://github.com/fx/tx/issues/3)) ([d98def6](https://github.com/fx/tx/commit/d98def6f3bd32e127bd68a7c67daf467b72354d8))
* add marketplace management plugin ([#7](https://github.com/fx/tx/issues/7)) ([97b7fac](https://github.com/fx/tx/commit/97b7facd99d737eaa8353331c5433a2ac6d66ebf))
* add shared plugin API ([#6](https://github.com/fx/tx/issues/6)) ([b8c5d3e](https://github.com/fx/tx/commit/b8c5d3e83d7a59b6586be93dacc852ff9f692aa1))
* **cli:** delegate command dispatch to plugin namespaces ([#20](https://github.com/fx/tx/issues/20)) ([e0d9f03](https://github.com/fx/tx/commit/e0d9f037fc0e83dd6880f124561492918f7ee857))
* load external marketplace plugins ([#8](https://github.com/fx/tx/issues/8)) ([f719395](https://github.com/fx/tx/commit/f719395d367c40315a54f22707e555fc8bde46ce))
* **marketplace:** install dependencies per plugin ([#16](https://github.com/fx/tx/issues/16)) ([e1ea2a4](https://github.com/fx/tx/commit/e1ea2a4421a05b96b439dd7b729567461a0f50f1))
* **marketplace:** use repository plugin config ([#12](https://github.com/fx/tx/issues/12)) ([649b2ba](https://github.com/fx/tx/commit/649b2ba27e8835061fca495944c578bee1388ae2))
* **plugin:** inject the command parser as a core dependency ([#19](https://github.com/fx/tx/issues/19)) ([e329cd4](https://github.com/fx/tx/commit/e329cd47b89858c599c09eb76473fc4baa55226b))
* **release:** automate package publishing ([#14](https://github.com/fx/tx/issues/14)) ([85523c4](https://github.com/fx/tx/commit/85523c42eb2ea43337cbbdf003c67b38976052bb))


### Bug Fixes

* **cli:** keep plugin load failures out of the dispatch exit code ([#17](https://github.com/fx/tx/issues/17)) ([8212052](https://github.com/fx/tx/commit/82120524f9a2dcf9fb2254950ad7616a44177c89))
