# Short takes

## 45 · View source

Here's a little party trick for web developers. Open an account page, find your name, then view the original page source and see if you can still find it.

Those two searches are asking different questions. What does the page look like now? And what did the server actually send me?

On the Perk account demo I can find the greeting in both. The lovely thing about that second search is that it's very difficult to impress it with a loading spinner.

## 46 · The cheapest feature

I can delete the JavaScript from a Perk website and still give you a back button, a way to open three articles at once, keyboard navigation between links and the ability to send an exact page to a friend.

The browser brought all of that with it.

Before I ask a coding agent to build a new navigation system, I want to know which of those features it plans to give back.

## 47 · The meeting I'd like to have

“Can we make the dashboard faster?”

Possibly. Which bit are you waiting for?

“There's a number at the top that tells me whether I've got any orders. I open the page twenty times a day to look at that number.”

Now we've got somewhere. In Perk I can make that number part of the first response and let the order history arrive later.

We've just discovered that the dashboard, for this particular person, is one number surrounded by a website.

## 48 · The most interesting line is missing

Go and look at the Perk account page. There's a display name on the server and a display name in the browser editor.

Find me the bit of application code that asks for the name again when the editor opens.

You can spend quite a long time looking for that line. The compiler worked out the editor would need the value and sent it across with the page.

Sometimes the best way to explain a framework is to go looking for a job you used to have.

## 49 · A very small code review

Here's a change that looks harmless. Yesterday you passed a person's display name into a handler. Today you pass in the whole person.

In Perk that can change what gets serialised into the page.

Same button. Same label. Same screenshot. Potentially quite a different parcel of information going over the network.

That's why, when I review a change to a template, I sometimes open the response and have a look at what else came along.

## 50 · Your second user

If you're building something with accounts, please give your coding agent two imaginary people to work with.

With one person, you can show that Alice can see Alice's orders. With two, you can start asking whether Bob can see them too.

Perk's account demo takes that question all the way down to the data response.

It's amazing how many perfectly convincing demos you can give of a broken permissions system if you've only got one customer.

## 51 · What's a static website?

People hear “static site” and imagine a page that sits there like a photograph.

Open the Perk Hello example. Type your name. Click the counter. Reset it.

That page can be rendered ahead of time. We knew enough to make the file before you turned up. We had absolutely no idea what you were going to type.

Static tells you when we made the document. It leaves quite a lot of room for what you do with it afterwards.

## 52 · When zero costs a lot

Zero JavaScript. Wonderful. Now tick twenty things off a to-do list over a slow connection, one request at a time.

Still happy?

Perk's to-do demo is a lovely demonstration of what plain forms can do. It's also a really good way to start a conversation about where you'd add JavaScript.

I'd start with the bit you're about to do twenty times.

## 53 · The wrong success message

A button that says “Saved” is making a fairly serious claim for a little blue rectangle.

Does it mean you've clicked? Does it mean we've sent a request? Has the server accepted the change? Could I open this on another machine and find it?

When I ask an agent to build a save flow in Perk, I like to finish the brief with “Now load the record again.”

That's when we find out whether the button was telling the truth.

## 54 · Why learn a framework if AI writes it?

If an agent writes a thousand lines of code in a minute, when exactly were you planning to learn what they do?

I like to start with the questions I can answer from outside the code. What came down in the HTML? What did we send to the browser? What request did that click make?

Perk gives you ways to inspect all three.

You can delegate a lot of typing. You're still the person who has to decide whether the result makes sense.

## 55 · Turn the Wi-Fi off

Try this on the Perk account demo. Let the page finish loading. Turn the Wi-Fi off, assuming the server's on another machine.

Open the editor. Type a name. Cancel. All local.

Now try to load recent activity for the first time. Suddenly that connection matters.

You've just drawn a diagram of the architecture using one switch.

## 56 · The dinner party answer

What does Perk do?

You write down what a web page should look like and what should happen when somebody touches it. Perk works out how to make the first version in Rust and generates the JavaScript for the parts that need to respond in the browser.

And sometimes it looks at the whole thing and goes, “Actually, we're finished. Here's the page.”

I think that's my favourite outcome.
