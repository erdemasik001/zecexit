// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {Test} from "forge-std/Test.sol";
import {ExitAttestationRegistry} from "../src/ExitAttestationRegistry.sol";

contract ExitAttestationRegistryTest is Test {
    function test_PlaceholderDeploys() public {
        assertEq(new ExitAttestationRegistry().VERSION(), 0);
    }
}
