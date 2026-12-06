import XCTest

final class MediaSelectionUITests: XCTestCase {
    @MainActor
    func testMixedSelectionShowsOversizeAndUnsupportedFilesWithoutUploading() {
        continueAfterFailure = false
        let app = openMediaFixture()
        app.buttons["item.test-media-selection"].tap()

        let valid = outcome(1, in: app)
        XCTAssertTrue(reveal(valid, in: app))
        XCTAssertEqual(app.staticTexts["item.media.outcome-file.1"].label, "wearable.png")
        XCTAssertTrue(valid.label.localizedCaseInsensitiveContains("not uploaded"))

        let oversized = outcome(2, in: app)
        XCTAssertTrue(reveal(oversized, in: app))
        XCTAssertEqual(app.staticTexts["item.media.outcome-file.2"].label, "oversized-photo.png")
        XCTAssertTrue(oversized.label.contains("20 MiB"))

        let unsupported = outcome(3, in: app)
        XCTAssertTrue(reveal(unsupported, in: app))
        XCTAssertEqual(app.staticTexts["item.media.outcome-file.3"].label, "unsupported.txt")
        XCTAssertTrue(unsupported.label.localizedCaseInsensitiveContains("is unsupported"))
    }

    @MainActor
    func testCancellingPreparationShowsFeedbackAndAllowsReselection() {
        continueAfterFailure = false
        let app = openMediaFixture(delayed: true)
        let pickFixture = app.buttons["item.test-media-selection"]
        pickFixture.tap()

        let cancelUpload = app.buttons["item.media.cancel-upload"]
        XCTAssertTrue(reveal(cancelUpload, in: app))
        cancelUpload.tap()
        let message = app.staticTexts["item.media.transfer-message"]
        XCTAssertTrue(reveal(message, in: app))
        XCTAssertTrue(message.label.localizedCaseInsensitiveContains("cancelled"))
        XCTAssertTrue(cancelUpload.waitForNonExistence(timeout: 10))
        XCTAssertTrue(pickFixture.isEnabled)
    }

    @MainActor
    private func openMediaFixture(delayed: Bool = false) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments += ["--wardrobe-ui-fixture", "--wardrobe-ui-media-fixture"]
        if delayed { app.launchArguments.append("--wardrobe-ui-media-delay") }
        app.launch()

        let itemsTab = app.tabBars.buttons["Items"]
        XCTAssertTrue(itemsTab.waitForExistence(timeout: 10))
        itemsTab.tap()

        let seedRow = app.buttons["items.row.seed-item"]
        XCTAssertTrue(seedRow.waitForExistence(timeout: 10))
        seedRow.tap()
        XCTAssertTrue(app.staticTexts["item.detail.name"].waitForExistence(timeout: 10))

        XCTAssertTrue(reveal(app.buttons["item.test-media-selection"], in: app))
        return app
    }

    @MainActor
    private func outcome(_ index: Int, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: "item.media.outcome.\(index)").firstMatch
    }

    @MainActor
    private func reveal(_ element: XCUIElement, in app: XCUIApplication) -> Bool {
        for _ in 0..<7 {
            if element.exists && element.isHittable { return true }
            app.swipeUp()
        }
        return element.exists && element.isHittable
    }
}
