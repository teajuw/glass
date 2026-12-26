import XCTest

/// Talks to a stand-in Claude on a fake computer (see ios/README.md for how to start one):
/// `TEST_RUNNER_GLASS=127.0.0.1:21777 xcodebuild test …`.
final class TalkTests: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() async throws {
        continueAfterFailure = false
        let address = try XCTUnwrap(ProcessInfo.processInfo.environment["GLASS"], "TEST_RUNNER_GLASS isn't set")
        await MainActor.run {
            XCUIDevice.shared.orientation = .portrait
            app.launchArguments = ["-address", address, "-stats", "YES"]
            app.launch()
        }
    }

    @MainActor private func shoot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor private func say(_ text: String) {
        let field = app.textFields["message"].exists ? app.textFields["message"] : app.textViews["message"]
        XCTAssertTrue(field.waitForExistence(timeout: 20))
        field.tap()
        field.typeText(text)
        app.buttons["button"].tap()
    }

    @MainActor private func expectReply(_ text: String) {
        let reply = app.staticTexts["reply"]
        expectation(for: NSPredicate(format: "label CONTAINS %@", text), evaluatedWith: reply)
        waitForExpectations(timeout: 20)
    }

    @MainActor func testAnswersUpright() {
        XCTAssertTrue(app.buttons["Talk to Claude"].waitForExistence(timeout: 20))
        shoot("upright")
        say("hello there")
        XCTAssertTrue(app.buttons["Unclear"].waitForExistence(timeout: 20))
        shoot("upright-asking")
        app.buttons["Unclear"].tap()
        expectReply("Okay")
        XCTAssertTrue(app.buttons["skip"].exists)
        shoot("upright-why")
        app.buttons["skip"].tap()

        say("again")
        XCTAssertTrue(app.buttons["Yes"].waitForExistence(timeout: 20))
        app.buttons["Yes"].tap()
        expectReply("All done")
        XCTAssertFalse(app.buttons["skip"].exists)
        shoot("upright-done")

        say("once more")
        XCTAssertTrue(app.buttons["stop"].waitForExistence(timeout: 20))
        app.buttons["stop"].tap()
        XCTAssertTrue(app.buttons["Talk to Claude"].waitForExistence(timeout: 20))
        XCTAssertFalse(app.buttons["Yes"].exists)

        say("after a stop")
        XCTAssertTrue(app.buttons["No"].waitForExistence(timeout: 20))
        // Away and back: the question is still there.
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.buttons["No"].waitForExistence(timeout: 20))
        expectation(for: NSPredicate(format: "enabled == true"), evaluatedWith: app.buttons["No"])
        waitForExpectations(timeout: 20)
        app.buttons["No"].tap()
        expectReply("Okay")
    }

    /// The fake computer has two displays.
    @MainActor func testSwitchesDisplayAndRemembersIt() {
        let displays = app.buttons["displays"]
        XCTAssertTrue(displays.waitForExistence(timeout: 20))
        displays.tap()
        shoot("upright-displays")
        app.buttons["Display 2"].tap()
        sleep(2)
        shoot("upright-display-2")
        // Another connection: still the one that was picked.
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(displays.waitForExistence(timeout: 20))
        sleep(2)
        displays.tap()
        XCTAssertTrue(app.buttons["Display 2"].isSelected)
        shoot("upright-display-2-again")
        app.buttons["Display 1"].tap()
    }

    /// A yes mustn't be asked for something that's partly out of sight without saying so.
    @MainActor func testLongCommandSaysThereIsMore() {
        say("hello")
        XCTAssertTrue(app.buttons["Yes"].waitForExistence(timeout: 20))
        XCTAssertFalse(app.buttons["more"].exists)
        app.buttons["Yes"].tap()
        expectReply("All done")

        // Numbered, so the pictures show whether anything was skipped.
        say((101...160).map { "step \($0) " }.joined() + "the end")
        XCTAssertTrue(app.buttons["Yes"].waitForExistence(timeout: 20))
        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(app.buttons["more"].waitForExistence(timeout: 20))
        shoot("sideways-long")
        // A page at a time, so the middle isn't skipped.
        var taps = 0
        while app.buttons["more"].exists, taps < 20 {
            app.buttons["more"].tap()
            taps += 1
            sleep(1)
            shoot("sideways-long-\(taps)")
        }
        XCTAssertGreaterThan(taps, 1)
        XCTAssertFalse(app.buttons["more"].exists)
        shoot("sideways-long-end")
        app.buttons["Yes"].tap()
        XCUIDevice.shared.orientation = .portrait
        expectReply("All done")
    }

    @MainActor func testSideways() {
        say("hello there")
        XCTAssertTrue(app.buttons["Yes"].waitForExistence(timeout: 20))
        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(app.buttons["Yes"].waitForExistence(timeout: 20))
        shoot("sideways-asking")
        // The full height of the phone, in the computer's shape: the fake one's is 16:9.
        let picture = app.descendants(matching: .any)["picture"].frame
        let screen = app.windows.firstMatch.frame
        XCTAssertEqual(picture.height, screen.height, accuracy: 1)
        XCTAssertEqual(picture.width, screen.height * 16 / 9, accuracy: 2)
        XCTAssertEqual(picture.midX, screen.midX, accuracy: 1)
        app.buttons["Yes"].tap()
        expectReply("All done")
        shoot("sideways-done")
        let button = app.buttons["button"]
        let before = button.frame
        // To the other side: the app remembers where it was left, also by an earlier run.
        let across = app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: before.midX > screen.midX + 20 ? 0.1 : 0.9, dy: 0.8))
        button.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.05, thenDragTo: across)
        sleep(1)
        XCTAssertNotEqual(button.frame.midX, before.midX, accuracy: 20)
        shoot("sideways-dragged")
        XCUIDevice.shared.orientation = .portrait
    }
}
