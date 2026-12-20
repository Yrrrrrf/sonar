# sonar: four-phase harness (dev, test, check, deploy). Bare `just` lists recipes.
set minimum-version := "1.57.0"
set shell := ["nu", "-c"]
set script-interpreter := ["nu"]
set unstable
set lists

import 'scripts/_shared.just'
import 'scripts/dev.just'
import 'scripts/test.just'
import 'scripts/check.just'
import 'scripts/deploy.just'
